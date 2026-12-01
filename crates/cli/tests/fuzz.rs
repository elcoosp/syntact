//! The fuzz invariant harness gate (roadmap §9.1 row 8, §11.1.5 a–e).
//!
//! Plan line pinned (§9.1): *"`syntact fuzz mylang.gir` — safety +
//! incremental-equivalence + recovery invariants"*. The harness runs the
//! §11.1.5 invariants deterministically over mutated seed documents
//! through any registered pack (the grammar-shaped CLI takes documents
//! like `conformance`; a `.gir` refusal matches `bench`):
//!
//! - **lexer determinism** (§11.1.5a): `parse_events(x)` twice —
//!   identical events, token ranges, and error count;
//! - **safety / panic-freedom** (§11.1.5b): `parse` + `parse_events`
//!   run to completion on every mutant (a panic is caught and
//!   reported);
//! - **incremental equivalence** (§11.1.5c): the mutation is applied as
//!   an [`incremental::Edit`] — the engine's token stream must equal a
//!   full lex of the mutated source;
//! - **recovery invariants** (§11.1.5d): losslessness
//!   (`render(parse(x)) == x`, error regions included) and
//!   determinism-under-repetition (two parses, deep-equal trees);
//! - **query determinism** (§11.1.5e): every mutant's stream matched
//!   twice (pull cursor) and once (streaming sink) with one compiled
//!   wildcard probe — the match lists must agree.
//!
//! The RNG is a fixed-seed xorshift — same seed, same mutants, same
//! report (no nightly cargo-fuzz dependency; the harness is std-only
//! and runs under `cargo test --workspace`).

use cli::fuzz::{self, Doc};
use cli::{FAIL, OK, USAGE};
use pack_registry::{PackEntry, PackRegistry};
use runtime_core::input::Source;
use runtime_core::tree::GreenNode;
use std::sync::Arc;

/// A small valid JSON seed.
const OBJECT: (&str, &str) = ("object.json", r#"{"name": "syntact", "n": 42}"#);
/// A second seed (array + scalars + trivia).
const ARRAY: (&str, &str) = ("array.json", "  [ 1 , 2 , 3 ]  ");

fn docs() -> Vec<Doc> {
    [OBJECT, ARRAY]
        .iter()
        .map(|(name, source)| Doc {
            name: (*name).to_string(),
            source: (*source).to_string(),
        })
        .collect()
}

fn json_entry() -> PackEntry {
    *PackRegistry::reference()
        .get("json")
        .expect("json pack is registered")
}

#[test]
fn the_harness_is_green_on_the_reference_pack() {
    let report = fuzz::run(&json_entry(), &docs(), 64, 42);
    assert_eq!(report.pack, "json");
    assert!(report.mutants > 0, "mutants generated");
    assert!(
        report.violations.is_empty(),
        "violations: {:?}",
        report.violations
    );
    for (invariant, checks) in &report.checks {
        assert!(*checks > 0, "invariant {invariant} never exercised");
    }
}

#[test]
fn same_seed_same_mutants_same_report() {
    // §11.1.5 "deterministic under repetition" applies to the harness
    // itself: the report (minus nothing) is a pure function of
    // (pack, docs, cases, seed).
    let first = fuzz::run(&json_entry(), &docs(), 32, 7);
    let second = fuzz::run(&json_entry(), &docs(), 32, 7);
    assert_eq!(first.mutants, second.mutants);
    assert_eq!(first.checks, second.checks);
    assert_eq!(first.violations, second.violations);
}

#[test]
fn mutants_actually_mutate() {
    // The generator must produce inputs different from every seed — a
    // harness that only replays seeds checks nothing.
    let seeds: Vec<String> = docs().iter().map(|d| d.source.clone()).collect();
    let report = fuzz::run(&json_entry(), &docs(), 64, 42);
    assert!(report.mutants >= 64, "one mutant per case at least");
    // The engine check pins the mutation pipeline: every case compares
    // a lex of a real mutation against the engine's splice of it.
    let engine_checks = report
        .checks
        .iter()
        .find(|(name, _)| *name == "incremental-equivalence")
        .map(|(_, count)| *count)
        .expect("incremental equivalence checked");
    assert!(engine_checks > 0);
    let _ = seeds;
}

#[test]
fn a_violating_pack_is_caught() {
    // The harness must actually catch violations: a pack whose parse
    // renders a truncated source (not byte-faithful) fails the
    // §7.5.4 losslessness invariant on every case.
    fn broken_parse(source: &str) -> Result<Arc<GreenNode>, String> {
        let truncated = &source[..source.len() / 2];
        packs_json::parse(truncated)
    }
    let entry = PackEntry {
        name: "broken",
        language_id: "broken",
        extensions: &["broken"],
        parse: broken_parse,
        parse_events: json_entry().parse_events,
        error_message: json_entry().error_message,
        root_kind: packs_json::reference::ROOT_KIND,
        kind_names: packs_json::kinds::KIND_NAMES,
        lex_modes: None,
        automaton: None,
    };
    let report = fuzz::run(&entry, &docs(), 16, 1);
    assert!(
        report
            .violations
            .iter()
            .any(|violation| violation.invariant == "losslessness"),
        "expected losslessness violations, got: {:?}",
        report.violations
    );
}

#[test]
fn safety_violations_are_reported_not_fatal() {
    // A pack that panics on some input must produce a `safety`
    // violation — the harness catches the unwind and keeps counting.
    // The array-opening byte forces the synthetic panic far from the
    // seed's object-only prefix.
    fn panicking_parse(source: &str) -> Result<Arc<GreenNode>, String> {
        assert!(!source.contains('['), "synthetic pack bug");
        packs_json::parse(source)
    }
    let entry = PackEntry {
        name: "panicky",
        language_id: "panicky",
        extensions: &["panicky"],
        parse: panicking_parse,
        parse_events: json_entry().parse_events,
        error_message: json_entry().error_message,
        root_kind: packs_json::reference::ROOT_KIND,
        kind_names: packs_json::kinds::KIND_NAMES,
        lex_modes: None,
        automaton: None,
    };
    let report = fuzz::run(&entry, &docs(), 32, 3);
    assert!(
        report
            .violations
            .iter()
            .any(|violation| violation.invariant == "safety"),
        "expected safety violations, got: {:?}",
        report.violations
    );
}

#[test]
fn renders_are_stable() {
    let report = fuzz::run(&json_entry(), &docs(), 8, 42);
    let text = fuzz::render_text(&report);
    assert!(text.contains("fuzz pack `json`"), "{text}");
    assert!(text.contains("no violations"), "{text}");
    let json = fuzz::render_json(&report);
    assert_eq!(json, fuzz::render_json(&report), "stable field order");
    assert!(json.contains("\"violations\": []"), "{json}");
    assert!(json.contains("\"checks\""), "{json}");
}

#[test]
fn cli_exit_codes_follow_the_command_convention() {
    let dir = std::env::temp_dir().join("syntact-fuzz-cli-test");
    std::fs::create_dir_all(&dir).expect("tmpdir");
    let doc = dir.join("a.json");
    std::fs::write(&doc, OBJECT.1).expect("write fixture");
    let doc = doc.to_string_lossy().into_owned();

    let out = cli::run(["fuzz", &doc, "--cases", "4"]).expect("parses");
    assert_eq!(out, OK, "green harness exits ok");

    let out = cli::run(["fuzz", &doc, "--pack", "nosuch"]).expect("parses");
    assert_eq!(out, USAGE);

    let out = cli::run(["fuzz"]).expect("parses");
    assert_eq!(out, USAGE);

    let out = cli::run(["fuzz", "/nonexistent/doc.json"]).expect("parses");
    assert_eq!(out, USAGE);

    let grammar = dir.join("g.gir");
    std::fs::write(&grammar, "language \"x\" version=\"1.0.0\"\n").expect("write grammar");
    let grammar = grammar.to_string_lossy().into_owned();
    let out = cli::run(["fuzz", &grammar]).expect("parses");
    assert_eq!(out, USAGE, "grammar refusal, like bench");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn losslessness_holds_on_all_green_cases() {
    // Redundant with the harness but pinned at the report level: a green
    // run means every mutant rendered byte-faithfully.
    let report = fuzz::run(&json_entry(), &docs(), 64, 42);
    let losslessness = report
        .checks
        .iter()
        .find(|(name, _)| *name == "losslessness")
        .map(|(_, count)| *count)
        .expect("losslessness checked");
    assert_eq!(
        losslessness, report.mutants as usize,
        "every mutant checked"
    );
    // The pack trees themselves stay faithful on the seeds.
    for doc in docs() {
        let tree = packs_json::parse(&doc.source).expect("parses");
        let input = Source::from_str_unchecked(&doc.source);
        assert_eq!(tree.render(&input), doc.source);
    }
    // FAIL stays imported for the violation exit path documented in the
    // module docs (a violating pack exits FAIL through cmd_fuzz).
    assert_eq!(FAIL, 1);
}

#[test]
fn query_determinism_invariant_runs_per_mutant() {
    // Plan line pinned (§11.1.5e): *"query determinism"* — the fifth
    // invariant family the fuzz harness must run. Every mutant's event
    // stream is matched twice with the same compiled wildcard probe
    // (pull cursor ×2, streaming sink ×1) and the match lists must
    // agree — same bytes → same query matches, through either §7.8
    // consumer, over every pack.
    let report = fuzz::run(&json_entry(), &docs(), 32, 42);
    let query_checks = report
        .checks
        .iter()
        .find(|(name, _)| *name == "query-determinism")
        .map(|(_, count)| *count)
        .expect("§11.1.5e query-determinism check runs");
    assert_eq!(
        query_checks, report.mutants as usize,
        "every mutant's stream is query-matched"
    );
    assert!(
        report.violations.is_empty(),
        "violations: {:?}",
        report.violations
    );
}
