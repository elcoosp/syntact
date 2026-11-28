//! Green-tree interning gates (roadmap §7.6, ADR-004).
//!
//! Plan line pinned (docs/architecture-and-roadmap.md §7.6, interning
//! bullet): "Interning/dedup: NodeCache-style hash-consing with
//! pre-hashing, whole-node dedup (biome), >3-children cutoff (rowan's
//! measured trade-off); expected saving ~17% on repetitive files (rowan's
//! rustc measurement) and far more on generated/repetitive code."
//!
//! Issue 008's outcome claims "`NodeCache` interning" shipped; the cache
//! shipped as a slot (`NodeCache { _private: () }`), not a dedup — the
//! tests below pin the working hash-consing: equal-content subtrees
//! converge on one canonical `Arc` (the first occurrence arms the shape,
//! the second promotes it, every later occurrence hits — unique shapes
//! never pay a byte of retention), positions stay per-occurrence (token
//! leaves carry `text_len`; offsets are derived, never stored), and the
//! >3-children cutoff keeps wide nodes out of the cache.

use std::collections::HashSet;
use std::ops::Range;
use std::sync::Arc;

use runtime_core::events::{Output, Step};
use runtime_core::input::Source;
use runtime_core::sink::drive_sink;
use runtime_core::tree::{GreenChild, GreenNode, NodeCache, TreeBuilder};
use runtime_core::view::{WalkEvent, walk};

/// Pack a step slice into an `Output` (same shape the tree.rs unit tests
/// drive).
fn pack(steps: &[Step]) -> Output {
    let mut stream = Vec::new();
    for step in steps {
        match *step {
            Step::Enter { kind } => stream.push(Output::pack_enter(kind)),
            Step::Exit => stream.push(Output::pack_exit()),
            Step::Token { kind, n_raw } => stream.push(Output::pack_token(kind, n_raw)),
            Step::Error { diag } => stream.push(Output::pack_error(diag)),
        }
    }
    Output { stream }
}

/// Drive `steps` + `ranges` over `source` into one root tree; returns the
/// root and the cache so the caller can read the build's dedup stats.
fn build(
    steps: &[Step],
    ranges: &[Range<u32>],
    source: &Source<'_>,
) -> (Arc<GreenNode>, Arc<NodeCache>) {
    let cache = Arc::new(NodeCache::new());
    let mut builder = TreeBuilder::with_source(Arc::clone(&cache), source);
    drive_sink(&pack(steps), ranges, &mut builder).expect("drives");
    let root = builder.finish().expect("single root");
    (root, cache)
}

/// Walk one node subtree, collecting interior-node identities.
fn collect_ptrs(node: &Arc<GreenNode>, kind: u16, ptrs: &mut HashSet<usize>, count: &mut usize) {
    if node.kind == kind {
        *count += 1;
        ptrs.insert(Arc::as_ptr(node) as usize);
    }
    for child in &node.children {
        if let GreenChild::Node(n) = child {
            collect_ptrs(n, kind, ptrs, count);
        }
    }
}

/// Collect the distinct allocation identities and the logical count of
/// every interior node of `kind`.
fn interior_ptrs(root: &Arc<GreenNode>, kind: u16) -> (HashSet<usize>, usize) {
    let mut ptrs = HashSet::new();
    let mut count = 0usize;
    collect_ptrs(root, kind, &mut ptrs, &mut count);
    (ptrs, count)
}

/// Four identical `ITEM(2) { tok(1) tok(2) }` subtrees over "x1x1x1x1".
fn repetitive() -> (Arc<GreenNode>, Arc<NodeCache>, Source<'static>) {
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
    let (root, cache) = build(&steps, &ranges, &src);
    (root, cache, src)
}

/// The §7.6 acceptance: whole-node dedup fires on repetitive content,
/// structural sharing is real (four logical ITEM nodes behind two
/// allocations — the first arms, the second's Arc becomes canonical and
/// carries occurrences 3+4), render stays byte-faithful, and token
/// positions are per-occurrence.
#[test]
fn repetitive_subtrees_share_the_armed_canonical_with_derived_positions() {
    let (root, cache, src) = repetitive();

    // 1. The dedup fired: occurrence 1 arms the shape (Seen, a miss),
    //    occurrence 2 promotes (its Arc becomes canonical — a miss),
    //    occurrences 3-4 hit the canonical. ROOT is not an attempt at
    //    all — it has four children, so the >3-children cutoff skips it
    //    before any lookup.
    let stats = cache.stats();
    assert_eq!(stats.node_dedup_hits, 2, "occurrences 3-4 hit the cache");
    assert_eq!(stats.node_dedup_misses, 2, "arm + promote");

    // 2. Structural sharing: four logical ITEM nodes, two allocations.
    let (ptrs, items) = interior_ptrs(&root, 2);
    assert_eq!(items, 4, "four ITEM nodes logically");
    assert_eq!(ptrs.len(), 2, "occurrences 3+4 share the canonical Arc");

    // 3. Byte-faithfulness survives dedup.
    assert_eq!(root.render(&src), "x1x1x1x1");

    // 4. Positions are per-occurrence: the shared subtree reports the
    //    byte range of EACH occurrence, not of the first build.
    let token_ranges: Vec<Range<u32>> = walk(&root)
        .filter_map(|event| match event {
            WalkEvent::Token { range, .. } => Some(range),
            _ => None,
        })
        .collect();
    // The synthesized EOF leaf rides the walk too — its zero-width span
    // derives to the source end.
    let expected: Vec<Range<u32>> = (0..4u32)
        .flat_map(|i| {
            let base = i * 2;
            [base..base + 1, base + 1..base + 2]
        })
        .chain(std::iter::once(8..8))
        .collect();
    assert_eq!(token_ranges, expected, "derived, per-occurrence ranges");

    // 5. Logical counting still reports every occurrence.
    assert_eq!(root.node_count(), 5, "ROOT + four ITEMs");
}

/// Hash-consing is content-exact: same shape, different text — no hit.
#[test]
fn equal_shape_different_text_never_dedups() {
    let mut steps = vec![Step::Enter { kind: 0 }];
    let mut ranges = Vec::new();
    for base in [0u32, 2] {
        steps.push(Step::Enter { kind: 2 });
        steps.push(Step::Token { kind: 1, n_raw: 1 });
        steps.push(Step::Token { kind: 2, n_raw: 1 });
        steps.push(Step::Exit);
        ranges.push(base..base + 1);
        ranges.push(base + 1..base + 2);
    }
    steps.push(Step::Exit);
    let src = Source::from_str_unchecked("x1y2");
    let (root, cache) = build(&steps, &ranges, &src);
    let stats = cache.stats();
    assert_eq!(stats.node_dedup_hits, 0, "different content must not hit");
    let (ptrs, items) = interior_ptrs(&root, 2);
    assert_eq!(items, 2);
    assert_eq!(ptrs.len(), 2, "two distinct allocations");
    assert_eq!(root.render(&src), "x1y2");
}

/// The >3-children cutoff (rowan's measured trade-off): wide nodes skip
/// the cache entirely, so four-child subtrees never dedup.
#[test]
fn wide_nodes_skip_the_cache() {
    let mut steps = vec![Step::Enter { kind: 0 }];
    let mut ranges = Vec::new();
    for i in 0..2u32 {
        steps.push(Step::Enter { kind: 3 });
        for j in 0..4u32 {
            steps.push(Step::Token { kind: 1, n_raw: 1 });
            let base = i * 4 + j;
            ranges.push(base..base + 1);
        }
        steps.push(Step::Exit);
    }
    steps.push(Step::Exit);
    let src = Source::from_str_unchecked("abcdabcd");
    let (root, cache) = build(&steps, &ranges, &src);
    let stats = cache.stats();
    assert_eq!(
        stats.node_dedup_hits, 0,
        ">3-children cutoff: wide nodes are never interned"
    );
    let (ptrs, wides) = interior_ptrs(&root, 3);
    assert_eq!(wides, 2);
    assert_eq!(ptrs.len(), 2, "two distinct allocations");
    assert_eq!(root.render(&src), "abcdabcd");
}
