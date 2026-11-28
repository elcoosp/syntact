//! The bench budget report gate (roadmap §9.1, §10.1, §10.2 — issue-free
//! plan item; the §9.1 command list's fourth row).
//!
//! Plan line pinned (§9.1): *"`syntact bench mylang.gir` — criterion
//! suites + budget report vs tree-sitter baseline"* and (§10.2) *"a
//! report artifact (`syntact bench --save-baseline`)"*. The report half
//! lands here as a CLI artifact over the registered packs — the §10.1
//! budget rows are per-pack numbers (§10.1 names JSON/TOML packs), and
//! the criterion suites stay `cargo bench -p bench`. Budgets are only
//! gated in release builds (the §10.1 numbers are x86-64 release
//! budgets); debug runs report rows with `pass: null`.
//!
//! Everything below drives the public [`cli::bench`] engine and
//! [`cli::run`] — the same seam the binary uses.

use std::path::PathBuf;
use std::time::Duration;

use cli::bench::{self, Budget, Doc};
use cli::{OK, USAGE};
use pack_registry::PackRegistry;

/// A small valid JSON document.
const OBJECT: (&str, &str) = ("object.json", r#"{"name": "syntact", "n": 42}"#);
/// A second document with different shape (array + scalars).
const ARRAY: (&str, &str) = ("array.json", "  [ 1 , 2 ]  ");

fn docs() -> Vec<Doc> {
    [OBJECT, ARRAY]
        .iter()
        .map(|(name, source)| Doc {
            name: (*name).to_string(),
            source: (*source).to_string(),
        })
        .collect()
}

fn json_entry() -> pack_registry::PackEntry {
    *PackRegistry::reference()
        .get("json")
        .expect("json pack is registered")
}

fn write_doc(dir: &std::path::Path, name: &str, source: &str) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, source).expect("write fixture");
    path
}

#[test]
fn measure_reports_structured_rows_per_document() {
    let report = bench::measure(&json_entry(), &docs(), 3);
    assert_eq!(report.pack, "json");
    assert_eq!(report.iters, 3);
    assert_eq!(report.documents.len(), 2);

    let object = &report.documents[0];
    assert_eq!(object.name, "object.json");
    assert_eq!(object.bytes, OBJECT.1.len() as u64);
    assert!(object.tokens > 0, "tokens counted");
    assert!(object.nodes > 0, "green nodes counted");
    assert!(object.parse_ns_per_byte > 0.0, "parse median measured");
    assert!(object.lossless, "render(parse(x)) == x holds");
}

#[test]
fn tree_build_row_is_measured_separately() {
    // §10.1's tree-build budget is a distinct subsystem row: the
    // events→green build through `runtime_core::sink::drive_sink`, timed
    // apart from the parse.
    let report = bench::measure(&json_entry(), &docs(), 3);
    let object = &report.documents[0];
    let tree = object.tree_ns_per_node.expect("tree build measured");
    assert!(tree > 0.0, "tree build median measured");
}

#[test]
fn budget_evaluation_is_deterministic_in_the_limit_not_the_machine() {
    // A generous limit passes; a zero limit fails — independent of how
    // fast the host is (the §10.1 gate must not be machine-dependent in
    // tests).
    let generous = [Budget {
        id: "parse-full",
        label: "full parse vs §10.1 ≤6 ns/B on JSON",
        unit: "ns/B",
        limit: f64::from(u32::MAX),
        applies_to: &["json"],
    }];
    let strict = [Budget {
        id: "parse-full",
        label: "full parse vs §10.1 ≤6 ns/B on JSON",
        unit: "ns/B",
        limit: 0.0,
        applies_to: &["json"],
    }];
    let measured = bench::measure(&json_entry(), &docs(), 3);

    let gated = bench::evaluate(&measured, &generous, true);
    assert_eq!(gated.budgets.len(), 1);
    assert_eq!(gated.budgets[0].pass, Some(true), "generous limit passes");

    let failed = bench::evaluate(&measured, &strict, true);
    assert_eq!(failed.budgets[0].pass, Some(false), "zero limit fails");

    // Debug-style informational mode: rows are reported, never judged.
    let info = bench::evaluate(&measured, &strict, false);
    assert_eq!(info.budgets[0].pass, None, "ungated rows stay null");
}

#[test]
fn budgets_only_apply_to_their_named_packs() {
    // §10.1 states the full-parse budget "on JSON" — other packs report
    // the row as not applicable instead of inventing limits.
    let budgets = [Budget {
        id: "parse-full",
        label: "full parse vs §10.1 ≤6 ns/B on JSON",
        unit: "ns/B",
        limit: 6.0,
        applies_to: &["json"],
    }];
    let measured = bench::measure(&json_entry(), &docs(), 3);
    let judged = bench::evaluate(&measured, &budgets, true);
    // The plan's 6 ns/B may pass or fail depending on the host — the
    // deterministic contract is that an applicable pack gets judged.
    assert!(
        judged.budgets[0].pass.is_some(),
        "applicable budget is judged, not skipped"
    );
    assert_eq!(
        bench::plan_budgets().len(),
        2,
        "§10.1 rows wired: full parse + tree build"
    );
}

#[test]
fn json_render_is_deterministic_and_complete() {
    let budgets = bench::plan_budgets();
    let measured = bench::measure(&json_entry(), &docs(), 3);
    let report = bench::evaluate(&measured, &budgets, false);
    let first = bench::render_json(&report);
    let second = bench::render_json(&report);
    assert_eq!(first, second, "field order and formatting are stable");
    for key in [
        "\"pack\": \"json\"",
        "\"documents\": [",
        "\"parse_ns_per_byte\":",
        "\"tree_ns_per_node\":",
        "\"lossless\": true",
        "\"budgets\": [",
        "\"pass\": null",
    ] {
        assert!(first.contains(key), "json missing {key}:\n{first}");
    }
    assert_eq!(bench::render_json(&report), first);
}

#[test]
fn baseline_roundtrip_and_delta_compare() {
    // §10.2: the report artifact is `syntact bench --save-baseline`.
    let dir = std::env::temp_dir().join("syntact-bench-baseline-test");
    let _ = std::fs::remove_dir_all(&dir);

    let budgets = bench::plan_budgets();
    let measured = bench::measure(&json_entry(), &docs(), 3);
    let report = bench::evaluate(&measured, &budgets, false);

    let written = bench::save_baseline(&report, &dir).expect("baseline saved");
    assert!(written.ends_with("bench-report.json"), "{written}");
    assert!(std::fs::metadata(&written).is_ok());

    let loaded = bench::load_baseline(std::path::Path::new(&written)).expect("baseline loads");
    assert_eq!(loaded.pack, report.pack);
    let names: Vec<&str> = loaded.documents.iter().map(|d| d.name.as_str()).collect();
    assert_eq!(names, ["object.json", "array.json"]);

    let deltas = bench::compare(&report, &loaded);
    assert_eq!(deltas.len(), 2, "one delta per document");
    for delta in &deltas {
        // Re-measured medians differ; the delta must just be finite and
        // signed.
        assert!(delta.delta_pct.is_finite());
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cli_exit_codes_follow_the_command_convention() {
    let dir = std::env::temp_dir().join("syntact-bench-cli-test");
    std::fs::create_dir_all(&dir).expect("tmpdir");
    let doc = write_doc(&dir, "a.json", OBJECT.1);
    let doc = doc.to_string_lossy().into_owned();

    // Debug build: budgets are reported, not judged — exit OK.
    let out = cli::run(["bench", &doc, "--pack", "json", "--iters", "2"]).expect("parses");
    assert_eq!(out, OK, "bench over a valid document exits ok");

    // Unknown pack → usage error.
    let out = cli::run(["bench", &doc, "--pack", "nosuch"]).expect("parses");
    assert_eq!(out, USAGE);

    // No documents → usage error.
    let out = cli::run(["bench"]).expect("parses");
    assert_eq!(out, USAGE);

    // A grammar file is a named refusal: budgets are per-pack (§10.1).
    let grammar = write_doc(&dir, "g.gir", "language \"x\" version=\"1.0.0\"\n");
    let grammar = grammar.to_string_lossy().into_owned();
    let out = cli::run(["bench", &grammar]).expect("parses");
    assert_eq!(out, USAGE);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn unreadable_document_is_a_usage_error() {
    let out = cli::run(["bench", "/nonexistent/doc.json"]).expect("parses");
    assert_eq!(out, USAGE);
}

#[test]
fn json_flag_renders_machine_readable_output() {
    // `--json` (the §9.1 rule: all commands support it) is reachable
    // through `run`; the payload shape is pinned by the render test.
    let dir = std::env::temp_dir().join("syntact-bench-json-flag-test");
    std::fs::create_dir_all(&dir).expect("tmpdir");
    let doc = write_doc(&dir, "b.json", ARRAY.1);
    let doc = doc.to_string_lossy().into_owned();
    // Smoke: the command accepts --json without erroring (output goes to
    // stdout, which the run seam does not capture — the shape is pinned
    // by `json_render_is_deterministic_and_complete`).
    let out = cli::run(["bench", &doc, "--json", "--iters", "1"]).expect("parses");
    assert_eq!(out, OK);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn median_of_sorted_runs_is_the_reported_stat() {
    // The median is computed over sorted per-run durations — pinned with
    // a synthetic harness so the stat cannot silently become the mean.
    let runs = [
        Duration::from_nanos(5),
        Duration::from_nanos(1),
        Duration::from_nanos(3),
    ];
    assert_eq!(bench::median_ns(&runs), 3);
    let even = [
        Duration::from_nanos(4),
        Duration::from_nanos(1),
        Duration::from_nanos(2),
        Duration::from_nanos(3),
    ];
    assert_eq!(
        bench::median_ns(&even),
        3,
        "lower middle of the sorted half"
    );
}
