//! The per-pack coverage snapshot (roadmap §11.3, "Coverage-driven
//! development"): "Every pack publishes: conformance %, determinism
//! score, recovery metrics, bench deltas vs baseline — as snapshot
//! files in-repo (OXC `tasks/coverage` model)."
//!
//! This suite pins the seam the snapshot is generated from: a
//! registry-agnostic per-pack runner over the same four gates as the
//! issue-017 runner (budgets, losslessness, balance, determinism),
//! embedded per-pack corpora, and a deterministic markdown render. The
//! published file itself (`docs/metrics/pack-metrics.md`) is gated by
//! `crates/cli/tests/pack_metrics.rs`; this suite proves the engine the
//! numbers come from.

use harness::Corpus;
use harness::coverage::{PackCoverage, corpus_text, render_snapshot, run_pack};
use packs_json::reference::ROOT_KIND as JSON_ROOT;

/// A registry-shaped pack under test: the JSON pack through the same
/// structural entry-point shape `pack_registry::PackEntry` carries.
fn run_json(corpus: &Corpus) -> PackCoverage {
    run_pack(
        "json",
        packs_json::parse,
        packs_json::reference::parse_events,
        JSON_ROOT,
        corpus,
    )
}

#[test]
fn valid_and_budgeted_cases_aggregate_all_green() {
    let corpus = Corpus::parse(
        "=== scalars\ntolerated 0\n---\n[1, true, null]\n=== broken\ntolerated 2\n---\n{\"a\": }\n",
    )
    .expect("parses");
    let coverage = run_json(&corpus);
    assert_eq!(coverage.name, "json");
    assert_eq!(coverage.documents, 2);
    assert_eq!(coverage.recovery_cases, 1);
    assert_eq!(coverage.tolerated_budget, 2);
    assert!((coverage.lossless_pct - 100.0).abs() < f64::EPSILON);
    assert!((coverage.deterministic_pct - 100.0).abs() < f64::EPSILON);
    assert!((coverage.budget_pass_pct - 100.0).abs() < f64::EPSILON);
    assert!(coverage.all_green, "{coverage:?}");
}

#[test]
fn budget_overrun_breaks_all_green() {
    let corpus = Corpus::parse("=== broken\ntolerated 0\n---\n{\"a\": }\n").expect("parses");
    let coverage = run_json(&corpus);
    assert!(!coverage.all_green);
    assert!(coverage.budget_pass_pct < 100.0);
    // Losslessness and determinism still hold: recovery is lossless.
    assert!((coverage.lossless_pct - 100.0).abs() < f64::EPSILON);
    assert!((coverage.deterministic_pct - 100.0).abs() < f64::EPSILON);
}

#[test]
fn a_header_without_a_body_refuses() {
    // The format's documented contract (`corpus.rs`): *"a header
    // missing `---`"* is a [`CorpusError`] — a bare header at EOF (or
    // before the next header) is a truncated case, not an empty one,
    // so the refusal names the header instead of silently parsing a
    // case with no source.
    let error = Corpus::parse("=== header only\n").expect_err("refuses");
    assert!(
        error.0.contains("header only"),
        "the refusal names the header: {error}"
    );
    let error = Corpus::parse("=== one\n---\n[]\n=== two\n").expect_err("refuses");
    assert!(
        error.0.contains("two"),
        "the refusal names the header: {error}"
    );
}

#[test]
fn empty_corpus_scores_full_marks_without_cases() {
    let corpus = Corpus::parse("# nothing\n").expect("parses");
    let coverage = run_json(&corpus);
    assert_eq!(coverage.documents, 0);
    assert!(coverage.all_green);
    assert!((coverage.budget_pass_pct - 100.0).abs() < f64::EPSILON);
}

#[test]
fn every_pack_has_an_embedded_corpus() {
    for name in [
        "json",
        "toml",
        "python",
        "typescript",
        "rust",
        "c",
        "sql",
        "ini",
        "csv",
        "markdown",
    ] {
        let text =
            corpus_text(name).unwrap_or_else(|| panic!("no embedded corpus for pack `{name}`"));
        let parsed = Corpus::parse(text).expect("embedded corpus parses");
        assert!(
            parsed.len() >= 4,
            "pack `{name}` corpus too thin: {} cases",
            parsed.len()
        );
    }
    assert!(corpus_text("nope").is_none());
}

#[test]
fn embedded_json_corpus_is_all_green_through_coverage() {
    let text = corpus_text("json").expect("json corpus");
    let corpus = Corpus::parse(text).expect("parses");
    let coverage = run_json(&corpus);
    assert!(coverage.all_green, "{coverage:?}");
}

#[test]
fn snapshot_render_is_deterministic() {
    let corpus = Corpus::parse("=== scalars\ntolerated 0\n---\n[]\n").expect("parses");
    let a = run_json(&corpus);
    let b = run_json(&corpus);
    let text_a = render_snapshot(&[a]);
    let text_b = render_snapshot(&[b]);
    assert_eq!(text_a, text_b);
    assert!(text_a.contains("| json |"));
    assert!(text_a.contains("lossless %"));
}
