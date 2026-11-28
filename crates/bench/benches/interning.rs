//! Criterion suite for the §7.6 green-tree interning seam: the
//! [`runtime_core::tree::NodeCache`] hash-consing backend the tree
//! builder consults on every completed node. Plan line pinned
//! (docs/architecture-and-roadmap.md §7.6): "Interning/dedup:
//! NodeCache-style hash-consing with pre-hashing, whole-node dedup
//! (biome), >3-children cutoff (rowan's measured trade-off); expected
//! saving ~17% on repetitive files (rowan's rustc measurement)". The
//! suite guards the build cost with interning active (the steady-state
//! document is exactly the repetitive shape the dedup targets) and the
//! shared-cache amortization path (one cache across repeated parses of
//! the same content — rowan's "one cache shared across parses").

use std::sync::Arc;

use criterion::{Criterion, criterion_group, criterion_main};
use packs_json::parse;
use runtime_core::events::{Output, Step};
use runtime_core::input::Source;
use runtime_core::sink::drive_sink;
use runtime_core::tree::{NodeCache, TreeBuilder};

/// Full parse + tree build through the pack's standard path — the
/// interning cache is live on every completed node.
fn build_interned(source: &str) -> usize {
    match parse(source) {
        Ok(tree) => tree.node_count(),
        Err(_) => 0,
    }
}

/// Re-parse the same content through ONE cache: every build after the
/// first is a cache hit cascade (content-exact keys, derived positions).
/// The returned hit count guards that amortization actually fires.
fn build_shared_cache(
    steps: &[Step],
    ranges: &[std::ops::Range<u32>],
    source: &Source<'_>,
    cache: &Arc<NodeCache>,
) -> u64 {
    let mut builder = TreeBuilder::with_source(Arc::clone(cache), source);
    let mut stream = Vec::with_capacity(steps.len());
    for step in steps {
        stream.push(match *step {
            Step::Enter { kind } => Output::pack_enter(kind),
            Step::Exit => Output::pack_exit(),
            Step::Token { kind, n_raw } => Output::pack_token(kind, n_raw),
            Step::Error { diag } => Output::pack_error(diag),
        });
    }
    drive_sink(&Output { stream }, ranges, &mut builder).expect("drives");
    let root = builder.finish().expect("one root");
    root.node_count() as u64
}

fn interning(c: &mut Criterion) {
    // The standard path: fresh cache per parse (every pack constructs
    // one), interning on the whole build.
    for (source, name) in [
        (bench::small_document(), "small"),
        (bench::medium_document(), "medium"),
        (bench::steady_state_document(), "steady"),
    ] {
        c.bench_function(&format!("tree/build_interned/{name}"), |b| {
            b.iter(|| build_interned(&source));
        });
    }

    // The shared-cache amortization path: a repetitive 4× pair document
    // re-parsed through one cache. The first parse interns; the rest hit.
    let mut steps = vec![Step::Enter { kind: 0 }];
    let mut ranges = Vec::new();
    for i in 0..4u32 {
        steps.push(Step::Enter { kind: 2 });
        steps.push(Step::Token { kind: 1, n_raw: 1 });
        steps.push(Step::Token { kind: 2, n_raw: 1 });
        steps.push(Step::Exit);
        let base = i * 2;
        ranges.push(base..base + 1);
        ranges.push(base + 1..base + 2);
    }
    steps.push(Step::Exit);
    let src = Source::from_str_unchecked("x1x1x1x1");
    let cache = Arc::new(NodeCache::new());
    let _ = build_shared_cache(&steps, &ranges, &src, &cache);
    let hits_before = cache.stats().node_dedup_hits;
    c.bench_function("tree/build_shared_cache/repetitive", |b| {
        b.iter(|| build_shared_cache(&steps, &ranges, &src, &cache));
    });
    let hits_after = cache.stats().node_dedup_hits;
    assert!(
        hits_after > hits_before,
        "shared-cache reparse must hit the interning cache"
    );
}

criterion_group!(benches, interning);
criterion_main!(benches);
