//! Example: the §11.3 per-pack conformance snapshot — "Every pack
//! publishes: conformance %, determinism score, recovery metrics,
//! bench deltas vs baseline — as snapshot files in-repo (OXC
//! `tasks/coverage` model)".
//!
//! Drives [`harness::coverage`] the way `syntact metrics` and the
//! snapshot gate (`crates/cli/tests/pack_metrics.rs`) do: every
//! registered pack's embedded corpus through the four conformance
//! gates, wired from the pack-registry reference roster. The printed
//! markdown is byte-identical to `docs/metrics/pack-metrics.md` — the
//! same render, so the example, the CLI, and the CI gate cannot
//! disagree about the numbers.
//!
//! Run: `cargo run -p cli --example pack_metrics`

use harness::Corpus;
use harness::coverage::{corpus_text, render_snapshot, run_pack};
use pack_registry::PackRegistry;

fn main() {
    let registry = PackRegistry::reference();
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
    print!("{}", render_snapshot(&covers));
    for cover in &covers {
        println!(
            "  {:<10} recovery cases: {} (tolerated budget {})",
            cover.name, cover.recovery_cases, cover.tolerated_budget,
        );
    }
    if covers.iter().all(|cover| cover.all_green) {
        println!("all {} packs green", covers.len());
    } else {
        println!("FAIL: a pack missed a gate — run `syntact metrics` for the details");
    }
}
