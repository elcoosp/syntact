//! # coverage — the per-pack conformance snapshot engine (§11.3)
//!
//! The "coverage-driven development" seam of the roadmap §11.3:
//! "Every pack publishes: conformance %, determinism score, recovery
//! metrics, bench deltas vs baseline — as snapshot files in-repo (OXC
//! `tasks/coverage` model)."
//!
//! Concretely:
//!
//! - [`run_pack`] runs one pack's uniform entry points over a
//!   [`Corpus`] through the same four gates as the issue-017 runner
//!   (budgets, losslessness, balance, determinism) — parameterized by
//!   the pack instead of hardcoded to packs-json. The function shapes
//!   are kept structural (the `runtime-core::query` precedent: the
//!   kernel never depends on the registry); callers wire the
//!   `pack_registry` entries in.
//! - [`corpus_text`] serves the embedded per-pack corpora
//!   (`crates/harness/corpora/<pack>.txt`) — the dashboard's data of
//!   record, in-repo and diffable.
//! - [`render_snapshot`] renders the deterministic markdown table the
//!   published snapshot (`docs/metrics/pack-metrics.md`) is gated
//!   byte-for-byte on — the "snapshot files in-repo" half of §11.3, and
//!   the data source for the per-pack conformance badge story (§9.4).
//!
//! Bench deltas stay with their own channels: the criterion suites and
//! the dhat allocation-budget gates in `crates/bench` measure against
//! pinned baselines per suite; this snapshot publishes the
//! corpus-verifiable channels (conformance, determinism, recovery
//! budgets), whose CI diff is byte-stable per ADR-013's emission
//! discipline.

use std::fmt::Write as _;
use std::ops::Range;
use std::sync::Arc;

use runtime_core::events::{self, Event};
use runtime_core::input::Source;
use runtime_core::tree::GreenNode;

use crate::corpus::Corpus;
use crate::runner::Report;

/// A pack's lossless parse entry point — the structural shape every
/// shipped pack and `pack_registry::ParseFn` exposes.
pub type ParseFn = fn(&str) -> Result<Arc<GreenNode>, String>;

/// A pack's event-stream entry point — the structural shape of
/// `pack_registry::ParseEventsFn`: `(events, token side table, error
/// count)`.
pub type ParseEventsFn = fn(&str) -> (Vec<Event>, Vec<(u16, Range<u32>)>, usize);

/// One pack's coverage aggregate over its corpus: the numbers the
/// snapshot publishes per pack (§11.3).
#[derive(Debug, Clone, PartialEq)]
pub struct PackCoverage {
    /// The pack name (the registry's lookup key).
    pub name: String,
    /// Cases run (corpus size).
    pub documents: usize,
    /// Total source bytes across the corpus.
    pub bytes: usize,
    /// Cases exercising recovery (`tolerated > 0` budgets).
    pub recovery_cases: usize,
    /// Sum of tolerated-error budgets across the corpus.
    pub tolerated_budget: usize,
    /// Cases passing every gate (the headline conformance %).
    pub conformance_pct: f64,
    /// `render(parse(x)) == x` rate.
    pub lossless_pct: f64,
    /// Two-run event-stream equality rate.
    pub deterministic_pct: f64,
    /// Recovered-error count within the tolerated budget rate.
    pub budget_pass_pct: f64,
    /// Every case passed every gate.
    pub all_green: bool,
    /// Per-case verdicts (the calibration and `--json` detail).
    pub cases: Vec<Report>,
}

/// Run one pack's entry points over `corpus` through the four gates.
#[must_use]
pub fn run_pack(
    name: &str,
    parse: ParseFn,
    parse_events: ParseEventsFn,
    root_kind: u16,
    corpus: &Corpus,
) -> PackCoverage {
    let mut cases = Vec::with_capacity(corpus.len());
    for case in corpus.cases() {
        let (events, tokens, errors) = parse_events(&case.source);
        let second = parse_events(&case.source);
        let deterministic = (events == second.0) && (tokens == second.1) && (errors == second.2);

        // Balance: wrap in the pack's implicit root and validate — the
        // issue-017 runner's gate, parameterized by the pack's root kind.
        let mut wrapped = Vec::with_capacity(events.len() + 2);
        wrapped.push(Event::Start {
            kind: root_kind,
            forward_parent: None,
        });
        wrapped.extend(events.iter().copied());
        wrapped.push(Event::Finish);
        let balanced = events::process(&wrapped).is_ok();

        // Losslessness through the full tree integration.
        let lossless = parse(&case.source).is_ok_and(|tree| {
            let input = Source::from_str_unchecked(&case.source);
            tree.render(&input) == case.source
        });

        let budget_ok = errors <= case.tolerated;
        let report = Report {
            name: case.name.clone(),
            errors,
            tolerated: case.tolerated,
            lossless,
            balanced,
            deterministic,
            pass: budget_ok && lossless && balanced && deterministic,
        };
        cases.push(report);
    }

    let documents = cases.len();
    let rate = |count: usize| -> f64 {
        if documents == 0 {
            100.0
        } else {
            100.0 * count as f64 / documents as f64
        }
    };
    let passed = cases.iter().filter(|report| report.pass).count();
    let lossless = cases.iter().filter(|report| report.lossless).count();
    let deterministic = cases.iter().filter(|report| report.deterministic).count();
    let budget_ok = cases
        .iter()
        .filter(|report| report.errors <= report.tolerated)
        .count();

    PackCoverage {
        name: name.to_owned(),
        documents,
        bytes: corpus.cases().iter().map(|case| case.source.len()).sum(),
        recovery_cases: corpus
            .cases()
            .iter()
            .filter(|case| case.tolerated > 0)
            .count(),
        tolerated_budget: corpus.cases().iter().map(|case| case.tolerated).sum(),
        conformance_pct: rate(passed),
        lossless_pct: rate(lossless),
        deterministic_pct: rate(deterministic),
        budget_pass_pct: rate(budget_ok),
        all_green: passed == documents,
        cases,
    }
}

/// The embedded per-pack corpus (the snapshot's data of record).
const JSON_CORPUS: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/corpora/json.txt"));
/// The toml corpus.
const TOML_CORPUS: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/corpora/toml.txt"));
/// The python corpus.
const PYTHON_CORPUS: &str =
    include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/corpora/python.txt"));
/// The typescript corpus.
const TYPESCRIPT_CORPUS: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/corpora/typescript.txt"
));
/// The rust corpus.
const RUST_CORPUS: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/corpora/rust.txt"));
/// The c corpus.
const C_CORPUS: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/corpora/c.txt"));
/// The sql corpus.
const SQL_CORPUS: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/corpora/sql.txt"));
/// The ini corpus.
const INI_CORPUS: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/corpora/ini.txt"));
/// The csv corpus.
const CSV_CORPUS: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/corpora/csv.txt"));
/// The markdown corpus.
const MARKDOWN_CORPUS: &str =
    include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/corpora/markdown.txt"));

/// The embedded corpus text for a registered pack name, in registration
/// order; `None` for names without an embedded corpus.
#[must_use]
pub fn corpus_text(name: &str) -> Option<&'static str> {
    match name {
        "json" => Some(JSON_CORPUS),
        "toml" => Some(TOML_CORPUS),
        "python" => Some(PYTHON_CORPUS),
        "typescript" => Some(TYPESCRIPT_CORPUS),
        "rust" => Some(RUST_CORPUS),
        "c" => Some(C_CORPUS),
        "sql" => Some(SQL_CORPUS),
        "ini" => Some(INI_CORPUS),
        "csv" => Some(CSV_CORPUS),
        "markdown" => Some(MARKDOWN_CORPUS),
        _ => None,
    }
}

/// One markdown table row cell (a percent formatted deterministically).
fn pct(value: f64) -> String {
    format!("{value:.1}")
}

/// Render the snapshot markdown the published file is gated on: one
/// row per pack in the given order (the registry's registration order),
/// byte-stable per ADR-013's emission discipline.
#[must_use]
pub fn render_snapshot(covers: &[PackCoverage]) -> String {
    let mut out = String::with_capacity(2048);
    out.push_str("# pack metrics — the §11.3 conformance snapshot\n");
    out.push('\n');
    out.push_str("Generated by `harness::coverage` over the embedded per-pack corpora in\n");
    out.push_str("`crates/harness/corpora/`; gated byte-for-byte by\n");
    out.push_str("`crates/cli/tests/pack_metrics.rs` (regen:\n");
    out.push_str("`SYNTACT_REGEN_METRICS=1 cargo test -p cli --test pack_metrics`).\n");
    out.push_str("Re-run on demand with `syntact metrics`.\n");
    out.push('\n');
    out.push_str("| pack | documents | bytes | recovery cases | tolerated budget | conformance % | lossless % | deterministic % | budget pass % |\n");
    out.push_str("|---|---:|---:|---:|---:|---:|---:|---:|---:|\n");
    for cover in covers {
        let _ = writeln!(
            &mut out,
            "| {} | {} | {} | {} | {} | {} | {} | {} | {} |",
            cover.name,
            cover.documents,
            cover.bytes,
            cover.recovery_cases,
            cover.tolerated_budget,
            pct(cover.conformance_pct),
            pct(cover.lossless_pct),
            pct(cover.deterministic_pct),
            pct(cover.budget_pass_pct),
        );
    }
    out.push('\n');
    out.push_str("The bench-delta channel of §11.3 stays with its own baselines: the\n");
    out.push_str("criterion suites and the dhat allocation-budget gates in\n");
    out.push_str("`crates/bench` measure against pinned budgets per suite.\n");
    out
}

#[cfg(test)]
mod tests {
    use super::{corpus_text, render_snapshot, run_pack};
    use crate::corpus::Corpus;

    #[test]
    fn budget_overrun_is_visible_in_the_aggregate() {
        let corpus = Corpus::parse("=== broken\ntolerated 0\n---\n{\"a\": }\n").expect("parses");
        let cover = run_pack(
            "json",
            packs_json::parse,
            packs_json::reference::parse_events,
            packs_json::reference::ROOT_KIND,
            &corpus,
        );
        assert!(!cover.all_green);
        assert!(cover.budget_pass_pct < 100.0);
    }

    #[test]
    fn render_is_stable_and_complete() {
        let corpus = Corpus::parse("=== scalars\ntolerated 0\n---\n[]\n").expect("parses");
        let cover = run_pack(
            "json",
            packs_json::parse,
            packs_json::reference::parse_events,
            packs_json::reference::ROOT_KIND,
            &corpus,
        );
        let text = render_snapshot(&[cover]);
        assert!(text.contains("| json | 1 |"));
        assert!(text.starts_with("# pack metrics — the §11.3 conformance snapshot\n"));
    }

    #[test]
    fn unknown_pack_has_no_corpus() {
        assert!(corpus_text("nope").is_none());
    }
}
