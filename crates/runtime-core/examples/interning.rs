//! Example: the §7.6 green-tree interning seam ([`NodeCache`] hash-consing).
//!
//! A repetitive document builds through the same [`TreeBuilder`] every
//! pack drives; equal-content subtrees come out as ONE `Arc<GreenNode>`
//! (the cache reports the dedup accounting), while the tree stays
//! byte-faithful and every token reports its own occurrence's offsets —
//! positions are derived from the walk, never stored in the leaves.
//!
//! Run: `cargo run -p runtime-core --example interning`

use std::ops::Range;
use std::sync::Arc;

use runtime_core::events::{Output, Step};
use runtime_core::input::Source;
use runtime_core::sink::drive_sink;
use runtime_core::tree::{GreenChild, NodeCache, TreeBuilder};
use runtime_core::view::{WalkEvent, walk};

/// Drive a ROOT over four identical `pair { key value }` subtrees — the
/// repetitive shape interning exists for.
fn repetitive() -> (
    Arc<runtime_core::tree::GreenNode>,
    Arc<NodeCache>,
    Source<'static>,
) {
    let mut steps = vec![Step::Enter { kind: 0 }];
    let mut ranges: Vec<Range<u32>> = Vec::new();
    for i in 0..4u32 {
        steps.push(Step::Enter { kind: 2 }); // pair
        steps.push(Step::Token { kind: 1, n_raw: 1 }); // key
        steps.push(Step::Token { kind: 2, n_raw: 1 }); // value
        steps.push(Step::Exit);
        let base = i * 2;
        ranges.push(base..base + 1);
        ranges.push(base + 1..base + 2);
    }
    steps.push(Step::Exit);
    let src = Source::from_str_unchecked("x1x1x1x1");
    let cache = Arc::new(NodeCache::new());
    let mut builder = TreeBuilder::with_source(Arc::clone(&cache), &src);
    drive_sink(
        &Output {
            stream: steps.iter().copied().map(pack).collect(),
        },
        &ranges,
        &mut builder,
    )
    .expect("drives");
    let root = builder.finish().expect("one root");
    (root, cache, src)
}

/// Pack one step into its 32-bit word (the demo's own stream packer).
fn pack(step: Step) -> u64 {
    match step {
        Step::Enter { kind } => Output::pack_enter(kind),
        Step::Exit => Output::pack_exit(),
        Step::Token { kind, n_raw } => Output::pack_token(kind, n_raw),
        Step::Error { diag } => Output::pack_error(diag),
    }
}

fn main() {
    let (root, cache, src) = repetitive();

    // The dedup accounting: four logical pair nodes, one cache hit per
    // repeated build (the wide ROOT skips the cache — >3-children cutoff).
    let stats = cache.stats();
    println!(
        "interning: {} dedup hits, {} misses",
        stats.node_dedup_hits, stats.node_dedup_misses
    );

    // Structural sharing: count DISTINCT allocations behind the four
    // logical pair nodes (the pairs are the root's direct children).
    let mut logical = 0usize;
    let mut distinct = std::collections::HashSet::new();
    for child in &root.children {
        if let GreenChild::Node(arc) = child {
            if arc.kind == 2 {
                logical += 1;
                distinct.insert(Arc::as_ptr(arc) as usize);
            }
        }
    }
    println!(
        "pairs: {logical} logical, {} distinct allocations",
        distinct.len()
    );

    // Byte-faithful and per-occurrence: the shared subtree renders equal
    // bytes at every position, and each token reports ITS occurrence.
    println!("render: {:?}", root.render(&src));
    let token_spans: Vec<String> = walk(&root)
        .filter_map(|event| match event {
            WalkEvent::Token { kind, range } => {
                Some(format!("kind{kind}@{}..{}", range.start, range.end))
            }
            _ => None,
        })
        .collect();
    println!("tokens: {}", token_spans.join(" "));
}
