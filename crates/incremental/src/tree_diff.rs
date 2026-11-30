//! Tree-level changed-ranges diffing (roadmap §7.7 step 6): the parallel
//! old/new green-tree walk that classifies every compared subtree as
//! [`SubtreeVerdict::Matches`]/[`SubtreeVerdict::MayDiffer`]/[`SubtreeVerdict::Differs`]
//! (the tree-sitter `get_changed_ranges.c` predicate shape, roadmap §2.2)
//! and reports the coalesced byte ranges where the trees disagree.
//!
//! # The seam
//!
//! [`diff_trees`] drives a [`DiffVisitor`] over the classification
//! events; [`changed_tree_ranges`] is the built-in consumer that
//! collects the new-source spans of every differing unit through
//! [`RangeCollector`]. The visitor is the observability point (the same
//! role [`crate::diff::changed_ranges`] plays for token streams) and its
//! `ControlFlow` return is the early-exit channel — the convention
//! already established by `structural_index::RegionSink` and
//! `runtime_core::view::visit`.
//!
//! # Comparison contract
//!
//! Two subtree pairs compare as follows, in DFS order, one visitor event
//! per comparison:
//!
//! - **Header refusal** — kind or error-flag disagreement refuses the
//!   whole subtree pair: one `Differs` event over both spans, no
//!   descent. The error flag rides parse diagnostics (a diagnostic that
//!   appears or clears is a change even when the bytes are identical),
//!   so its flip refuses the subtree.
//! - **Childless pair** — both sides have no children: `Matches`.
//! - **Descent** — headers agree with children present: one
//!   `MayDiffer` event, then the children align (below). No summary
//!   event fires for the pair itself; the children's events tell the
//!   story.
//! - **Token pair** — equal kind *and* text (over each side's own
//!   source) is `Matches`; anything else is `Differs` over the token
//!   spans. Tokens are compared by content, so a token that only
//!   *moved* (edit drift) still matches.
//! - **Mixed pair** (node vs token): `Differs` over the child spans.
//!
//! Children align one of two ways:
//!
//! - **Equal counts**: strict pairwise, every pair compared, sibling
//!   precision preserved.
//! - **Unequal counts** (insertion/deletion): maximal identical prefix
//!   and suffix are absorbed (full comparison, precise events); the
//!   first non-identical pair on each side is precisely handled and
//!   excluded; the unverified middle between them is refused as one
//!   `Differs` event over the middle spans. Sound and conservative:
//!   every changed byte lies inside a reported span, but elements
//!   realigned across an insertion point may be marked even though
//!   their content survived.
//!
//! A deletion (empty new middle) reports an empty new span, which
//! [`RangeCollector`] drops — downstream invalidation works on the new
//! tree, where deleted bytes leave nothing to invalidate. Purity: equal
//! sources always produce an empty report; differing sources always
//! produce at least one range.
//!
//! # The §7.6 change marks (the marked drive)
//!
//! [`diff_trees_marked`] is the same walk over trees whose
//! [`GreenNode::has_changes`] bits were maintained bottom-up by
//! [`runtime_core::tree::TreeBuilder::with_changed_ranges`] — the §7.6
//! "`has_changes` bit maintained bottom-up — exactly the fields
//! tree-sitter's changed-range diff and reuse checks consume"
//! contract. Both trees must carry the marks for the SAME edit (the
//! old tree: the edit's original byte range in old coordinates; the
//! new tree: the engine's changed ranges in new coordinates). Under
//! that contract a pair whose BOTH bits are false has every leaf
//! untouched by the edit — byte-identical sources around the edit and
//! identical lexer context (the engine's re-lex damage is exactly the
//! marked region) — so the pair classifies as [`SubtreeVerdict::Matches`]
//! WITHOUT descending: the O(changed) pruning tree-sitter's
//! `get_changed_ranges` rides on. The equivalence gate
//! (`tests/change_marks.rs`) pins marked ⊆ full plus exact equality on
//! drift-free edits, so a wrongly pruned pair would fail loudly.

use std::ops::ControlFlow;
use std::ops::Range;
use std::sync::Arc;

use runtime_core::tree::{GreenChild, GreenNode};

/// The classification of one compared subtree pair.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubtreeVerdict {
    /// The subtrees are structurally and textually identical.
    Matches,
    /// The headers agree — the walk descends into the children to
    /// decide (no summary is issued for the pair itself).
    MayDiffer,
    /// The subtrees disagree; `new_span` is the region to invalidate.
    Differs,
}

/// Observes the classification of every compared subtree pair.
///
/// One `subtree` call per comparison (see the module contract for when
/// each verdict fires). Returning
/// [`ControlFlow::Break`] halts the walk
/// immediately — the built-in [`RangeCollector`] never breaks, so the
/// default drive always visits every aligned pair.
pub trait DiffVisitor {
    /// One compared subtree pair: the verdict plus both byte spans
    /// (old-source and new-source coordinates).
    fn subtree(
        &mut self,
        verdict: SubtreeVerdict,
        old_span: Range<u32>,
        new_span: Range<u32>,
    ) -> ControlFlow<()>;
}

/// The built-in [`DiffVisitor`]: collects the new-source span of every
/// `Differs` event, canonicalizing (sorting, then coalescing
/// adjacent/overlapping spans) on read and dropping empty spans —
/// deletions leave nothing to invalidate in the new tree.
/// Canonicalize-on-read because the event order is DFS order, and a
/// refused middle fires *after* the suffix pair that stopped ahead of it.
#[derive(Debug, Default)]
pub struct RangeCollector {
    /// Changed ranges in new-source coordinates (push order).
    ranges: Vec<Range<u32>>,
}

impl RangeCollector {
    /// A fresh collector.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The canonical (sorted, coalesced) ranges collected so far.
    #[must_use]
    pub fn ranges(&self) -> Vec<Range<u32>> {
        canonical(&self.ranges)
    }

    /// Consume the collector into its canonical ranges.
    #[must_use]
    pub fn into_ranges(self) -> Vec<Range<u32>> {
        canonical(&self.ranges)
    }

    /// How many raw spans were collected (before canonicalization).
    #[must_use]
    pub fn len(&self) -> usize {
        self.ranges.len()
    }

    /// Whether nothing changed (the common no-edit case).
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.ranges.is_empty()
    }
}

impl DiffVisitor for RangeCollector {
    fn subtree(
        &mut self,
        verdict: SubtreeVerdict,
        _old_span: Range<u32>,
        new_span: Range<u32>,
    ) -> ControlFlow<()> {
        if verdict == SubtreeVerdict::Differs && !new_span.is_empty() {
            self.ranges.push(new_span);
        }
        ControlFlow::Continue(())
    }
}

/// Sort by start, then merge adjacent/overlapping spans (empty dropped).
fn canonical(ranges: &[Range<u32>]) -> Vec<Range<u32>> {
    let mut sorted: Vec<Range<u32>> = ranges.iter().filter(|r| r.start < r.end).cloned().collect();
    sorted.sort_by_key(|r| (r.start, r.end));
    let mut merged: Vec<Range<u32>> = Vec::with_capacity(sorted.len());
    for span in sorted {
        match merged.last_mut() {
            Some(last) if last.end >= span.start => last.end = last.end.max(span.end),
            _ => merged.push(span),
        }
    }
    merged
}

/// Diff two green trees, driving `visitor` over every classification
/// event in DFS order.
///
/// `old_source`/`new_source` back the token texts of each tree (green
/// trees are position-independent; token leaves carry ranges into their
/// own source). Spans reported to the visitor are absolute byte ranges
/// into the respective sources.
///
/// Returns [`ControlFlow::Break`] when the visitor broke the walk, and
/// [`ControlFlow::Continue`] when every aligned pair was visited.
pub fn diff_trees(
    old_tree: &Arc<GreenNode>,
    old_source: &str,
    new_tree: &Arc<GreenNode>,
    new_source: &str,
    visitor: &mut dyn DiffVisitor,
) -> ControlFlow<()> {
    drive_diff(old_tree, old_source, new_tree, new_source, visitor, false).0
}

/// [`diff_trees`] trusting the §7.6 change marks: a pair whose BOTH
/// [`GreenNode::has_changes`] bits are false classifies as
/// [`SubtreeVerdict::Matches`] without descending (see the module
/// contract). Both trees must have been built through
/// [`runtime_core::tree::TreeBuilder::with_changed_ranges`] for the
/// same edit — the old tree with the edit's original range, the new
/// tree with the engine's changed ranges — and the two sources must be
/// byte-identical outside the marked regions (the edit-application
/// invariant: applying an edit leaves every unedited byte in place, so
/// both-false bits mean untouched, byte-identical content). Under
/// inputs outside that invariant the marked walk's report is
/// undefined — the equivalence gate (`tests/change_marks.rs`) pins
/// marked ⊆ full plus exact equality on drift-free edits.
///
/// Returns [`ControlFlow::Break`] when the visitor broke the walk, and
/// [`ControlFlow::Continue`] when every aligned pair was visited.
pub fn diff_trees_marked(
    old_tree: &Arc<GreenNode>,
    old_source: &str,
    new_tree: &Arc<GreenNode>,
    new_source: &str,
    visitor: &mut dyn DiffVisitor,
) -> ControlFlow<()> {
    drive_diff(old_tree, old_source, new_tree, new_source, visitor, true).0
}

/// The walk's shared context: both sources (token texts), the visitor,
/// and whether the §7.6 pruning is on. Bundled so the recursive walk
/// carries one parameter instead of six.
struct Walk<'v> {
    old_source: &'v str,
    new_source: &'v str,
    visitor: &'v mut dyn DiffVisitor,
    /// The §7.6 pruning: pairs with both `has_changes` bits false match
    /// without descending.
    marked: bool,
}

/// The shared drive: `marked` selects the §7.6 pruning.
fn drive_diff(
    old_tree: &Arc<GreenNode>,
    old_source: &str,
    new_tree: &Arc<GreenNode>,
    new_source: &str,
    visitor: &mut dyn DiffVisitor,
    marked: bool,
) -> (ControlFlow<()>, bool) {
    let mut walk = Walk {
        old_source,
        new_source,
        visitor,
        marked,
    };
    compare(
        &mut walk,
        old_tree,
        0..old_tree.text_len,
        new_tree,
        0..new_tree.text_len,
    )
}

/// The [`RangeCollector`] convenience over [`diff_trees`]: the coalesced
/// new-source byte ranges where the trees disagree.
///
/// # Examples
///
/// ```
/// use std::sync::Arc;
///
/// use incremental::changed_tree_ranges;
/// use packs_json::parse;
///
/// let old = parse(r#"{"n": 1}"#).expect("parse");
/// let new = parse(r#"{"n": 42}"#).expect("parse");
/// assert_eq!(
///     changed_tree_ranges(&old, r#"{"n": 1}"#, &new, r#"{"n": 42}"#),
///     vec![6..8],
/// );
/// ```
#[must_use]
pub fn changed_tree_ranges(
    old_tree: &Arc<GreenNode>,
    old_source: &str,
    new_tree: &Arc<GreenNode>,
    new_source: &str,
) -> Vec<Range<u32>> {
    let mut collector = RangeCollector::new();
    let _ = diff_trees(old_tree, old_source, new_tree, new_source, &mut collector);
    collector.into_ranges()
}

/// Compare one subtree pair. Returns the visitor's flow (a break
/// propagates untouched) and whether the pair is fully identical.
fn compare(
    walk: &mut Walk<'_>,
    old: &GreenNode,
    old_span: Range<u32>,
    new: &GreenNode,
    new_span: Range<u32>,
) -> (ControlFlow<()>, bool) {
    // Header refusal: kind or error-flag disagreement. The error flag
    // rides diagnostics, so a diagnostic that appears or clears is a
    // change even when the bytes are identical.
    if old.kind != new.kind || old.has_error != new.has_error {
        let flow = walk
            .visitor
            .subtree(SubtreeVerdict::Differs, old_span, new_span);
        return (flow, false);
    }
    // The §7.6 pruning: both sides' bits false ⇒ every leaf inside is
    // untouched by the edit (byte-identical sources, identical lexer
    // context) ⇒ the pair matches without descending. The width check
    // keeps the spans the rest of the walk derives consistent.
    if walk.marked && !old.has_changes && !new.has_changes && old.text_len == new.text_len {
        let flow = walk
            .visitor
            .subtree(SubtreeVerdict::Matches, old_span, new_span);
        return (flow, true);
    }
    if old.children.is_empty() && new.children.is_empty() {
        let flow = walk
            .visitor
            .subtree(SubtreeVerdict::Matches, old_span, new_span);
        return (flow, true);
    }
    // Headers agree — descend; the children's events tell the story.
    let old_start = old_span.start;
    let new_start = new_span.start;
    let flow = walk
        .visitor
        .subtree(SubtreeVerdict::MayDiffer, old_span, new_span);
    if flow.is_break() {
        return (flow, false);
    }
    let mut identical = true;
    if old.children.len() == new.children.len() {
        // Strict pairwise: every pair compared, sibling precision kept.
        let mut old_cursor = old_start;
        let mut new_cursor = new_start;
        for (o, n) in old.children.iter().zip(new.children.iter()) {
            let olen = o.text_len();
            let nlen = n.text_len();
            let (flow, same) = compare_pair(
                walk,
                o,
                old_cursor..old_cursor.saturating_add(olen),
                n,
                new_cursor..new_cursor.saturating_add(nlen),
            );
            if flow.is_break() {
                return (flow, false);
            }
            identical &= same;
            old_cursor = old_cursor.saturating_add(olen);
            new_cursor = new_cursor.saturating_add(nlen);
        }
        return (ControlFlow::Continue(()), identical);
    }
    // Count misalignment: absorb identical prefix and suffix (full
    // comparison, precise events), refuse the unverified middle. The
    // first non-identical pair on each side is precisely handled and
    // excluded from the middle.
    let olen = old.children.len();
    let nlen = new.children.len();
    let min = olen.min(nlen);
    let old_bounds = child_offsets(old_start, &old.children);
    let new_bounds = child_offsets(new_start, &new.children);
    let mut p = 0usize;
    let mut prefix_stopped = false;
    while p < min {
        let (flow, same) = compare_pair(
            walk,
            &old.children[p],
            old_bounds[p]..old_bounds[p + 1],
            &new.children[p],
            new_bounds[p]..new_bounds[p + 1],
        );
        if flow.is_break() {
            return (flow, false);
        }
        identical &= same;
        if !same {
            prefix_stopped = true;
            break;
        }
        p += 1;
    }
    let handled = if prefix_stopped { p + 1 } else { p };
    // Suffix: full comparison from the back over the remainder.
    let mut s = 0usize;
    let mut suffix_stopped = false;
    while let (Some(oi), Some(ni)) = (olen.checked_sub(s + 1), nlen.checked_sub(s + 1)) {
        if oi < handled || ni < handled {
            break;
        }
        let (flow, same) = compare_pair(
            walk,
            &old.children[oi],
            old_bounds[oi]..old_bounds[oi + 1],
            &new.children[ni],
            new_bounds[ni]..new_bounds[ni + 1],
        );
        if flow.is_break() {
            return (flow, false);
        }
        if !same {
            suffix_stopped = true;
            break;
        }
        s += 1;
    }
    // The refused middle (inverted bounds mean one side has none; the
    // span end clamps to the start so the event stays well-formed).
    let old_mid_start = handled.min(olen);
    let new_mid_start = handled.min(nlen);
    let old_mid_end = if suffix_stopped {
        olen - 1 - s
    } else {
        olen - s
    };
    let new_mid_end = if suffix_stopped {
        nlen - 1 - s
    } else {
        nlen - s
    };
    let old_mid_end = old_mid_end.max(old_mid_start);
    let new_mid_end = new_mid_end.max(new_mid_start);
    if old_mid_start < old_mid_end || new_mid_start < new_mid_end {
        let old_mid = old_bounds[old_mid_start]..old_bounds[old_mid_end];
        let new_mid = new_bounds[new_mid_start]..new_bounds[new_mid_end];
        let flow = walk
            .visitor
            .subtree(SubtreeVerdict::Differs, old_mid, new_mid);
        if flow.is_break() {
            return (flow, false);
        }
        identical = false;
    }
    (ControlFlow::Continue(()), identical)
}

/// Compare one child pair (node/node, token/token, or mixed).
fn compare_pair(
    walk: &mut Walk<'_>,
    old: &GreenChild,
    old_span: Range<u32>,
    new: &GreenChild,
    new_span: Range<u32>,
) -> (ControlFlow<()>, bool) {
    match (old, new) {
        (GreenChild::Node(o), GreenChild::Node(n)) => compare(walk, o, old_span, n, new_span),
        (GreenChild::Token { kind: old_kind, .. }, GreenChild::Token { kind: new_kind, .. }) => {
            // Tokens compare by kind and text over each side's own
            // source; the spans are derived from the walk's running
            // cursors (leaves carry no position — the interned-tree
            // contract), so a shared subtree compares correctly at every
            // occurrence.
            let same = old_kind == new_kind
                && token_text(walk.old_source, &old_span) == token_text(walk.new_source, &new_span);
            let verdict = if same {
                SubtreeVerdict::Matches
            } else {
                SubtreeVerdict::Differs
            };
            let flow = walk.visitor.subtree(verdict, old_span, new_span);
            (flow, same)
        }
        // A node aligned against a token: no common structure to descend.
        _ => {
            let flow = walk
                .visitor
                .subtree(SubtreeVerdict::Differs, old_span, new_span);
            (flow, false)
        }
    }
}

/// The cumulative child boundaries of `children` starting at `start`
/// (`len + 1` entries; `bounds[i]..bounds[i+1]` is child `i`'s span).
fn child_offsets(start: u32, children: &[GreenChild]) -> Vec<u32> {
    let mut out = Vec::with_capacity(children.len() + 1);
    let mut cursor = start;
    out.push(cursor);
    for child in children {
        cursor = cursor.saturating_add(child.text_len());
        out.push(cursor);
    }
    out
}

/// Token text for a byte span, clipped to the source.
fn token_text<'s>(source: &'s str, range: &Range<u32>) -> &'s str {
    let start = (range.start as usize).min(source.len());
    let end = (range.end as usize).min(source.len()).max(start);
    &source[start..end]
}

#[cfg(test)]
mod tree_diff_tests {
    use std::sync::Arc;

    use super::{DiffVisitor, RangeCollector, SubtreeVerdict, changed_tree_ranges, diff_trees};
    use runtime_core::tree::{GreenChild, GreenNode};

    /// A hand-built interior node (`text_len` derived from the children).
    fn node(kind: u16, children: Vec<GreenChild>) -> Arc<GreenNode> {
        let text_len = children.iter().map(GreenChild::text_len).sum();
        Arc::new(GreenNode {
            error_cost: 0,
            has_changes: false,
            parse_state: runtime_core::tree::PARSE_STATE_NONE,
            kind,
            text_len,
            has_error: false,
            children,
        })
    }

    /// A hand-built interior child (the `GreenChild::Node` wrapper).
    fn n(kind: u16, children: Vec<GreenChild>) -> GreenChild {
        GreenChild::Node(node(kind, children))
    }

    /// A hand-built token leaf (its `text_len` — the walk derives the
    /// span).
    fn tok(kind: u16, text_len: u32) -> GreenChild {
        GreenChild::Token { kind, text_len }
    }

    /// A test visitor recording every classification event.
    #[derive(Default)]
    struct Log {
        events: Vec<(SubtreeVerdict, (u32, u32), (u32, u32))>,
    }
    impl DiffVisitor for Log {
        fn subtree(
            &mut self,
            verdict: SubtreeVerdict,
            old_span: std::ops::Range<u32>,
            new_span: std::ops::Range<u32>,
        ) -> std::ops::ControlFlow<()> {
            self.events.push((
                verdict,
                (old_span.start, old_span.end),
                (new_span.start, new_span.end),
            ));
            std::ops::ControlFlow::Continue(())
        }
    }

    #[test]
    fn identical_hand_built_trees_have_no_ranges() {
        let old = node(0, vec![tok(1, 2), tok(2, 2)]);
        let new = node(0, vec![tok(1, 2), tok(2, 2)]);
        assert_eq!(changed_tree_ranges(&old, "abcd", &new, "abcd"), vec![]);
    }

    #[test]
    fn token_text_change_marks_exactly_the_token() {
        let old = node(0, vec![tok(1, 2), tok(2, 2)]);
        let new = node(0, vec![tok(1, 2), tok(2, 2)]);
        assert_eq!(changed_tree_ranges(&old, "abcd", &new, "abXY"), vec![2..4]);
    }

    #[test]
    fn token_kind_change_marks_exactly_the_token() {
        let old = node(0, vec![tok(1, 2), tok(2, 2)]);
        let new = node(0, vec![tok(1, 2), tok(3, 2)]);
        assert_eq!(changed_tree_ranges(&old, "abcd", &new, "abcd"), vec![2..4]);
    }

    #[test]
    fn child_append_marks_the_appended_middle() {
        let old = node(0, vec![tok(1, 2)]);
        let new = node(0, vec![tok(1, 2), tok(2, 2)]);
        assert_eq!(changed_tree_ranges(&old, "ab", &new, "abxy"), vec![2..4]);
    }

    #[test]
    fn child_deletion_reports_no_new_bytes() {
        let old = node(0, vec![tok(1, 2), tok(2, 2)]);
        let new = node(0, vec![tok(1, 2)]);
        // The deletion's new middle is empty: nothing to invalidate in
        // the new tree, so the collector drops the empty span.
        assert_eq!(changed_tree_ranges(&old, "abcd", &new, "ab"), vec![]);
    }

    #[test]
    fn mixed_child_pair_marks_the_new_child_span() {
        let old = node(0, vec![tok(1, 2)]);
        let new = node(0, vec![n(1, vec![tok(2, 2)])]);
        assert_eq!(changed_tree_ranges(&old, "ab", &new, "ab"), vec![0..2]);
    }

    #[test]
    fn error_flag_flip_refuses_the_whole_subtree() {
        let old = node(0, vec![tok(1, 2)]);
        let mut flagged = node(0, vec![tok(1, 2)]);
        let root = Arc::get_mut(&mut flagged).expect("hand-built root is unique");
        root.has_error = true;
        assert_eq!(changed_tree_ranges(&old, "ab", &flagged, "ab"), vec![0..2]);
    }

    #[test]
    fn root_kind_mismatch_marks_the_whole_tree() {
        let old = node(0, vec![tok(1, 2)]);
        let new = node(7, vec![tok(1, 2)]);
        assert_eq!(changed_tree_ranges(&old, "ab", &new, "ab"), vec![0..2]);
    }

    #[test]
    fn adjacent_changed_tokens_coalesce() {
        let old = node(0, vec![tok(1, 1), tok(2, 1)]);
        let new = node(0, vec![tok(1, 1), tok(2, 1)]);
        assert_eq!(changed_tree_ranges(&old, "ab", &new, "xy"), vec![0..2]);
    }

    #[test]
    fn insertion_reports_at_the_gap_and_shifted_sibling() {
        // The inserted byte shifts the second token's range: under
        // derived positions the shift is expressed by SHAPE — the new
        // tree carries the gap as an inserted leaf, so the report covers
        // the gap AND the shifted sibling's new span, coalesced into one
        // range (a superset is safe for invalidation; the sibling's text
        // still matched where the pairs aligned pairwise).
        let old = node(0, vec![tok(1, 1), tok(2, 1)]);
        let new = node(0, vec![tok(1, 1), tok(9, 1), tok(2, 1)]);
        assert_eq!(changed_tree_ranges(&old, "ab", &new, "aXb"), vec![1..3]);

        // Identical shapes over identical content: no phantom change —
        // equal-shape trees match by content, not position.
        let same_old = node(0, vec![tok(1, 1), tok(2, 1)]);
        let same_new = node(0, vec![tok(1, 1), tok(2, 1)]);
        assert_eq!(
            changed_tree_ranges(&same_old, "ab", &same_new, "ab"),
            vec![]
        );
    }

    #[test]
    fn nested_descend_reports_only_the_changed_leaf() {
        // root { inner { tok(1, 1) } tok(2, 1) }: the inner leaf's
        // text changes ("a" → "b"), the outer sibling survives untouched
        // — the report must cover only the leaf.
        let old = node(0, vec![n(1, vec![tok(1, 1)]), tok(2, 1)]);
        let new = node(0, vec![n(1, vec![tok(1, 1)]), tok(2, 1)]);
        assert_eq!(changed_tree_ranges(&old, "ab", &new, "bb"), vec![0..1]);
    }

    /// A visitor counting events and breaking after the first `Differs`.
    struct FirstFault(RangeCollector, usize);
    impl DiffVisitor for FirstFault {
        fn subtree(
            &mut self,
            verdict: SubtreeVerdict,
            old_span: std::ops::Range<u32>,
            new_span: std::ops::Range<u32>,
        ) -> std::ops::ControlFlow<()> {
            self.1 += 1;
            let flow = self.0.subtree(verdict, old_span, new_span);
            if verdict == SubtreeVerdict::Differs {
                return std::ops::ControlFlow::Break(());
            }
            flow
        }
    }

    #[test]
    fn visitor_break_stops_the_walk_after_the_first_fault() {
        // Three sibling tokens over "abc" → "aXc": token 2 differs,
        // token 3 matches; breaking after the first Differs must halt
        // the walk with exactly that one range.
        let old = node(0, vec![tok(1, 1), tok(2, 1), tok(3, 1)]);
        let new = node(0, vec![tok(1, 1), tok(2, 1), tok(3, 1)]);
        let mut visitor = FirstFault(RangeCollector::new(), 0);
        let flow = diff_trees(&old, "abc", &new, "aXc", &mut visitor);
        assert_eq!(flow, std::ops::ControlFlow::Break(()));
        assert_eq!(visitor.0.into_ranges(), vec![1..2]);
        assert!(visitor.1 < 8, "walk stopped early: {} events", visitor.1);
    }

    #[test]
    fn may_differ_precedes_the_children_events() {
        let old = node(0, vec![n(1, vec![tok(1, 1)])]);
        let new = node(0, vec![n(1, vec![tok(1, 1)])]);
        let mut log = Log::default();
        let flow = diff_trees(&old, "a", &new, "a", &mut log);
        assert_eq!(flow, std::ops::ControlFlow::Continue(()));
        // root MayDiffer → inner MayDiffer → token Matches
        assert_eq!(
            log.events,
            vec![
                (SubtreeVerdict::MayDiffer, (0, 1), (0, 1)),
                (SubtreeVerdict::MayDiffer, (0, 1), (0, 1)),
                (SubtreeVerdict::Matches, (0, 1), (0, 1)),
            ]
        );
    }
}
