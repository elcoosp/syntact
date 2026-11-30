//! Criterion suite for the tree-level changed-ranges diff (§7.7): the
//! old/new green-tree walk on identical parses (the all-Matches cost)
//! and on a single-token edit, head-to-head against the token-level
//! brute-force diff over the same parses. Run-fast config — trends only.

use std::sync::Arc;

use criterion::{Criterion, criterion_group, criterion_main};
use incremental::changed_tree_ranges;
use incremental::diff::changed_ranges as token_changed_ranges;
use incremental::diff_trees_marked;
use incremental::{DiffVisitor, RangeCollector};
use packs_json::parse;
use runtime_core::tree::{GreenNode, TreeBuilder};

/// A marked variant of the packs' build pipeline: the event stream
/// wrapped in the implicit root + gap-covering trivia, driven through a
/// [`TreeBuilder`] carrying the §7.6 change marks. Mirrors
/// `tests/change_marks.rs` so the marked walk measures the same tree
/// shape the packs ship.
fn parse_marked(source: &str, marks: &[std::ops::Range<u32>]) -> Arc<GreenNode> {
    let (raw, ranges, _errors) = packs_json::reference::parse_events(source);
    let mut wrapped = Vec::with_capacity(raw.len() + 2);
    wrapped.push(runtime_core::events::Event::Start {
        kind: packs_json::reference::ROOT_KIND,
        forward_parent: None,
    });
    wrapped.extend(raw.iter().copied());
    wrapped.push(runtime_core::events::Event::Finish);
    let output = runtime_core::events::process(&wrapped).expect("wrapped stream balances");
    let plain: Vec<std::ops::Range<u32>> = ranges.iter().map(|(_, r)| r.clone()).collect();
    // The ADR-008 trivia partition (gap-covering records): without it the
    // tree's derived offsets drift from the source and every span-derived
    // comparison reads the wrong bytes.
    let len = u32::try_from(source.len()).unwrap_or(u32::MAX);
    let mut trivia = Vec::new();
    let mut cursor = 0_u32;
    for (_, range) in &ranges {
        if range.start > cursor {
            trivia.push(runtime_core::sink::TriviaRecord {
                kind: 14,
                range: cursor..range.start,
                trailing: false,
            });
        }
        cursor = cursor.max(range.end);
    }
    if cursor < len {
        trivia.push(runtime_core::sink::TriviaRecord {
            kind: 14,
            range: cursor..len,
            trailing: true,
        });
    }
    let src = runtime_core::input::Source::from_str_unchecked(source);
    let mut builder =
        TreeBuilder::with_source(Arc::new(runtime_core::tree::NodeCache::new()), &src);
    builder.attach_trivia_owned(trivia);
    builder.with_changed_ranges(marks);
    runtime_core::sink::drive_sink(&output, &plain, &mut builder).expect("drives");
    builder.finish().expect("single root")
}

/// A counting collector (the marked walk's pair-visit witness).
struct Counting(RangeCollector, usize);
impl DiffVisitor for Counting {
    fn subtree(
        &mut self,
        verdict: incremental::SubtreeVerdict,
        old_span: std::ops::Range<u32>,
        new_span: std::ops::Range<u32>,
    ) -> std::ops::ControlFlow<()> {
        self.1 += 1;
        self.0.subtree(verdict, old_span, new_span)
    }
}

fn tree_diff(c: &mut Criterion) {
    let old_source = bench::steady_state_document();
    let old: Arc<GreenNode> = parse(&old_source).expect("lossless parse");
    // Same-length single-token edit: the first `1.5` becomes `2.5`.
    let anchor = "\"k1\": 1.5";
    let at = old_source
        .find(anchor)
        .expect("steady-state fixture carries the anchor");
    let new_source = format!(
        "{}{}{}",
        &old_source[..at],
        "\"k1\": 2.5",
        &old_source[at + anchor.len()..]
    );
    let new: Arc<GreenNode> = parse(&new_source).expect("lossless parse");
    let old_tokens = old.token_ranges();
    let new_tokens = new.token_ranges();

    let mut group = c.benchmark_group("tree_diff");
    group.bench_function("identical_parses", |b| {
        b.iter(|| {
            let ranges = changed_tree_ranges(&old, &old_source, &old, &old_source);
            debug_assert!(ranges.is_empty(), "identical parses never change");
            ranges
        });
    });
    group.bench_function("single_token_edit", |b| {
        b.iter(|| changed_tree_ranges(&old, &old_source, &new, &new_source));
    });
    group.bench_function("token_level_brute_force", |b| {
        b.iter(|| token_changed_ranges(&old_tokens, &old_source, &new_tokens, &new_source));
    });

    // The §7.6 change marks: both sides built with the edit's marks (old
    // coordinates: the replaced anchor; new coordinates: the replacement
    // token's span), so the marked walk prunes everything outside the
    // edited region. Same-length edit: the marked walk must equal the
    // full walk's report (the gate pins it) at a fraction of the pairs.
    let old_marks: Vec<std::ops::Range<u32>> =
        std::iter::once(u32::try_from(at).unwrap()..u32::try_from(at + anchor.len()).unwrap())
            .collect();
    let old_marked = parse_marked(&old_source, &old_marks);
    let new_at = new_source.find("\"k1\": 2.5").expect("the replacement");
    let new_marks: Vec<std::ops::Range<u32>> = std::iter::once(
        u32::try_from(new_at).unwrap()..u32::try_from(new_at + "\"k1\": 2.5".len()).unwrap(),
    )
    .collect();
    let new_marked = parse_marked(&new_source, &new_marks);
    group.bench_function("single_token_edit_marked", |b| {
        b.iter(|| {
            let mut counter = Counting(RangeCollector::new(), 0);
            let _ = diff_trees_marked(
                &old_marked,
                &old_source,
                &new_marked,
                &new_source,
                &mut counter,
            );
            let ranges = counter.0.into_ranges();
            debug_assert_eq!(
                ranges,
                changed_tree_ranges(&old, &old_source, &new, &new_source)
            );
            ranges
        });
    });
    group.finish();
}

criterion_group!(
    name = tree_diff_suites;
    config = Criterion::default()
        .sample_size(20)
        .warm_up_time(std::time::Duration::from_millis(200))
        .measurement_time(std::time::Duration::from_secs(2));
    targets = tree_diff
);
criterion_main!(tree_diff_suites);
