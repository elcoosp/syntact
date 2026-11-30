//! The pack-metrics snapshot gate (roadmap §11.3, "Coverage-driven
//! development"): *"Every pack publishes: conformance %, determinism
//! score, recovery metrics, bench deltas vs baseline — as snapshot
//! files in-repo (OXC `tasks/coverage` model)."*
//!
//! The snapshot file (`docs/metrics/pack-metrics.md`) is generated from
//! `harness::coverage` over every registered pack's embedded corpus and
//! compared byte-for-byte here — the OXC coverage-file discipline: the
//! numbers are data, the CI diff is the regression gate, and the two
//! hard invariants (losslessness and determinism at 100 %, every
//! recovered error inside its tolerated budget) are asserted directly
//! so a red run explains itself instead of only diffing.
//!
//! Regen: `SYNTACT_REGEN_METRICS=1 cargo test -p cli --test pack_metrics`

use std::fs;
use std::path::{Path, PathBuf};

use harness::Corpus;
use harness::coverage::{corpus_text, render_snapshot, run_pack};

/// The workspace root (two levels up from this crate).
fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The snapshot document: every registered pack, registration order.
fn generate() -> Vec<harness::coverage::PackCoverage> {
    let registry = pack_registry::PackRegistry::reference();
    let mut covers = Vec::with_capacity(registry.len());
    for entry in registry.entries() {
        let text = corpus_text(entry.name).unwrap_or_else(|| {
            panic!(
                "pack `{}` has no embedded corpus (§11.3: every pack publishes)",
                entry.name
            )
        });
        let corpus = Corpus::parse(text).expect("embedded corpus parses");
        covers.push(run_pack(
            entry.name,
            entry.parse,
            entry.parse_events,
            entry.root_kind,
            &corpus,
        ));
    }
    covers
}

#[test]
fn pack_metrics_match_the_snapshot() {
    let covers = generate();
    assert!(!covers.is_empty(), "the registry is empty");
    for cover in &covers {
        assert!(
            (cover.lossless_pct - 100.0).abs() < f64::EPSILON,
            "{}: losslessness regressed — {} case(s) failed render(parse(x)) == x: {:?}",
            cover.name,
            cover.documents,
            cover
                .cases
                .iter()
                .filter(|case| !case.lossless)
                .map(|case| &case.name)
                .collect::<Vec<_>>(),
        );
        assert!(
            (cover.deterministic_pct - 100.0).abs() < f64::EPSILON,
            "{}: determinism regressed — two runs of the same document disagreed: {:?}",
            cover.name,
            cover
                .cases
                .iter()
                .filter(|case| !case.deterministic)
                .map(|case| &case.name)
                .collect::<Vec<_>>(),
        );
        assert!(
            (cover.budget_pass_pct - 100.0).abs() < f64::EPSILON,
            "{}: a recovery budget overran — tighten the corpus budget or fix the planner: {:?}",
            cover.name,
            cover
                .cases
                .iter()
                .filter(|case| case.errors > case.tolerated)
                .map(|case| (&case.name, case.errors, case.tolerated))
                .collect::<Vec<_>>(),
        );
        assert!(
            cover.all_green,
            "{}: conformance {} < 100 (balanced gate or case pass drifted)",
            cover.name, cover.conformance_pct,
        );
    }
    let generated = render_snapshot(&covers);
    let path = workspace_root().join("docs/metrics/pack-metrics.md");
    if std::env::var_os("SYNTACT_REGEN_METRICS").is_some() {
        fs::create_dir_all(path.parent().expect("under docs")).expect("create docs/metrics");
        fs::write(&path, &generated).expect("write snapshot");
        println!("regenerated {}", path.display());
        return;
    }
    let frozen = fs::read_to_string(&path).unwrap_or_else(|_| {
        panic!(
            "missing {} — regen with SYNTACT_REGEN_METRICS=1 cargo test \
             -p cli --test pack_metrics",
            path.display()
        )
    });
    assert_eq!(
        frozen, generated,
        "the pack metrics drifted from docs/metrics/pack-metrics.md — \
         review the diff, then regen with SYNTACT_REGEN_METRICS=1 cargo \
         test -p cli --test pack_metrics and commit"
    );
}
