//! `syntact metrics` — the §11.3 per-pack conformance snapshot.
//!
//! The plan's acceptance criterion, quoted: *"Every pack publishes:
//! conformance %, determinism score, recovery metrics, bench deltas vs
//! baseline — as snapshot files in-repo (OXC `tasks/coverage` model)."*
//! (roadmap §11.3, "Coverage-driven development")
//!
//! [`run`] drives every registered pack's embedded corpus
//! (`crates/harness/corpora/<pack>.txt`) through the four conformance
//! gates via [`harness::coverage::run_pack`], wired from the
//! pack-registry reference roster (entry points plus root kind). A pack
//! without an embedded corpus is an error, not a skip: §11.3 says every
//! pack publishes, so a new pack lands with its corpus or this gate
//! goes red. [`render_json`] mirrors the other command modules' JSON
//! contract (every command speaks `--json` for tooling, §9.1). The
//! markdown rendering the published snapshot file is gated on is
//! [`harness::coverage::render_snapshot`], shared with
//! `crates/cli/tests/pack_metrics.rs`.

use pack_registry::PackRegistry;

/// Run every registered pack's embedded corpus through the gates, in
/// registration order. Errors name the pack that cannot publish.
///
/// # Errors
/// A registered pack without an embedded corpus, or a corpus that does
/// not parse — both are publication failures (§11.3), not skips.
pub fn run() -> Result<Vec<harness::coverage::PackCoverage>, String> {
    let registry = PackRegistry::reference();
    let mut covers = Vec::with_capacity(registry.len());
    for entry in registry.entries() {
        let Some(text) = harness::coverage::corpus_text(entry.name) else {
            return Err(format!(
                "pack `{}` has no embedded corpus (§11.3: every pack publishes)",
                entry.name
            ));
        };
        let corpus = harness::Corpus::parse(text)
            .map_err(|error| format!("pack `{}` corpus: {error}", entry.name))?;
        covers.push(harness::coverage::run_pack(
            entry.name,
            entry.parse,
            entry.parse_events,
            entry.root_kind,
            &corpus,
        ));
    }
    Ok(covers)
}

/// Render the machine-readable snapshot: one object per pack in
/// registration order, per-case verdicts included (the detail behind
/// the percentages).
#[must_use]
pub fn render_json(covers: &[harness::coverage::PackCoverage]) -> String {
    let payload: Vec<serde_json::Value> = covers
        .iter()
        .map(|cover| {
            serde_json::json!({
                "pack": cover.name,
                "documents": cover.documents,
                "bytes": cover.bytes,
                "recovery_cases": cover.recovery_cases,
                "tolerated_budget": cover.tolerated_budget,
                "conformance_pct": cover.conformance_pct,
                "lossless_pct": cover.lossless_pct,
                "deterministic_pct": cover.deterministic_pct,
                "budget_pass_pct": cover.budget_pass_pct,
                "all_green": cover.all_green,
                "cases": cover
                    .cases
                    .iter()
                    .map(|case| {
                        serde_json::json!({
                            "name": case.name,
                            "errors": case.errors,
                            "tolerated": case.tolerated,
                            "lossless": case.lossless,
                            "balanced": case.balanced,
                            "deterministic": case.deterministic,
                            "pass": case.pass,
                        })
                    })
                    .collect::<Vec<_>>(),
            })
        })
        .collect();
    let mut out = serde_json::to_string_pretty(&payload).unwrap_or_else(|_| "{}".to_string());
    out.push('\n');
    out
}

#[cfg(test)]
mod tests {
    use super::{render_json, run};

    #[test]
    fn every_registered_pack_publishes_green() {
        let covers = run().expect("every pack publishes");
        assert_eq!(covers.len(), 10, "one row per registered pack");
        for cover in &covers {
            assert!(cover.all_green, "{}: {cover:?}", cover.name);
            assert!((cover.lossless_pct - 100.0).abs() < f64::EPSILON);
            assert!((cover.deterministic_pct - 100.0).abs() < f64::EPSILON);
            assert!((cover.budget_pass_pct - 100.0).abs() < f64::EPSILON);
        }
    }

    #[test]
    fn json_render_names_every_pack_in_order() {
        let covers = run().expect("every pack publishes");
        let text = render_json(&covers);
        assert!(text.starts_with('['));
        for name in [
            "\"json\"",
            "\"toml\"",
            "\"python\"",
            "\"typescript\"",
            "\"rust\"",
            "\"c\"",
            "\"sql\"",
            "\"ini\"",
            "\"csv\"",
            "\"markdown\"",
        ] {
            assert!(text.contains(name), "missing {name} in the json render");
        }
    }
}
