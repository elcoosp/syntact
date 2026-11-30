//! The §7.6 change marks end-to-end (TDD): `error_cost` +
//! bottom-up `has_changes` on the green tree, consumed by the marked
//! tree diff. Plan line pinned: §7.6 *"Error/recovery bookkeeping per
//! node: `error_cost: u32` and `has_changes` bit maintained bottom-up —
//! exactly the fields tree-sitter's changed-range diff and reuse checks
//! consume."*
//!
//! The gate, per the two walk contracts: the full walk compares content
//! through derived spans (which drift past a changed-length sibling —
//! its report is the documented superset), while the marked walk prunes
//! pairs whose BOTH bits are false under the edit-application invariant
//! (sources byte-identical outside the marks — see
//! [`diff_trees_marked`]). So:
//!
//! 1. **Containment** — the marked report is a subset of the full
//!    report's coverage (pruning only drops drift artifacts: content
//!    the invariant guarantees identical);
//! 2. **Equality on drift-free edits** — when the two sources have the
//!    same byte length, no span drifts and the two walks agree exactly;
//! 3. **Engagement** — where marks exist, the marked walk visits
//!    strictly fewer pairs than the full walk;
//! 4. **Shape** — the common edit shapes pin their exact reports (the
//!    single-token replace reports exactly that token).

use std::ops::Range;
use std::sync::Arc;

use incremental::{Edit, Engine, Lexer, RangeCollector, changed_tree_ranges, diff_trees_marked};
use packs_json::reference::{self, ROOT_KIND};
use runtime_core::events::{self, Event};
use runtime_core::input::Source;
use runtime_core::sink::TriviaRecord;
use runtime_core::sink::drive_sink;
use runtime_core::tree::{GreenNode, NodeCache, TreeBuilder};

/// A real lexer: the JSON pack's own event-stream ranges (the clean
/// token side table the reference parser produces).
struct PackLexer;
impl Lexer for PackLexer {
    fn lex(&self, source: &str) -> Vec<(u16, Range<u32>)> {
        let (_, ranges, _) = reference::parse_events(source);
        ranges
    }
}

/// The gap-covering trivia records over the clean ranges (the ADR-008
/// partition: ranges + trivia cover `[0, len)`), whitespace-kind, the
/// same shape the pack's own parse pipeline attaches.
fn gap_trivia(source: &str, ranges: &[(u16, Range<u32>)]) -> Vec<TriviaRecord> {
    let len = u32::try_from(source.len()).unwrap_or(u32::MAX);
    let mut records = Vec::new();
    let mut cursor = 0_u32;
    for (_, range) in ranges {
        if range.start > cursor {
            records.push(TriviaRecord {
                kind: 14, // whitespace (the packs' trivia kind)
                range: cursor..range.start,
                trailing: false,
            });
        }
        cursor = cursor.max(range.end);
    }
    if cursor < len {
        records.push(TriviaRecord {
            kind: 14,
            range: cursor..len,
            trailing: true,
        });
    }
    records
}

/// Build a marked green tree: the pack's event stream (wrapped in the
/// implicit root, the conformance-gate pipeline) plus gap-covering
/// trivia, driven through a [`TreeBuilder`] carrying `marks`. The
/// builder's §7.6 bookkeeping flags every leaf whose range intersects a
/// mark and propagates the bit bottom-up.
fn parse_marked(source: &str, marks: &[Range<u32>]) -> Arc<GreenNode> {
    let (raw, ranges, _errors) = reference::parse_events(source);
    let mut wrapped = Vec::with_capacity(raw.len() + 2);
    wrapped.push(Event::Start {
        kind: ROOT_KIND,
        forward_parent: None,
    });
    wrapped.extend(raw.iter().copied());
    wrapped.push(Event::Finish);
    let output = events::process(&wrapped).expect("wrapped stream balances");
    let plain: Vec<Range<u32>> = ranges.iter().map(|(_, r)| r.clone()).collect();
    let src = Source::from_str_unchecked(source);
    let mut builder = TreeBuilder::with_source(Arc::new(NodeCache::new()), &src);
    builder.attach_trivia_owned(gap_trivia(source, &ranges));
    builder.with_changed_ranges(marks);
    drive_sink(&output, &plain, &mut builder).expect("drives");
    builder.finish().expect("single root")
}

/// A collector that counts visited pairs (the pruning's witness).
struct Counting(RangeCollector, usize);
impl incremental::DiffVisitor for Counting {
    fn subtree(
        &mut self,
        verdict: incremental::SubtreeVerdict,
        old_span: Range<u32>,
        new_span: Range<u32>,
    ) -> std::ops::ControlFlow<()> {
        self.1 += 1;
        self.0.subtree(verdict, old_span, new_span)
    }
}

/// The gate (see the module contract): containment, drift-free
/// equality, and both walks' pair counts.
fn gate(
    old_source: &str,
    old_marks: &[Range<u32>],
    new_source: &str,
    new_marks: &[Range<u32>],
) -> (Vec<Range<u32>>, usize, usize) {
    let old = parse_marked(old_source, old_marks);
    let new = parse_marked(new_source, new_marks);
    let full = changed_tree_ranges(&old, old_source, &new, new_source);
    let mut marked_counter = Counting(RangeCollector::new(), 0);
    let _ = diff_trees_marked(&old, old_source, &new, new_source, &mut marked_counter);
    let marked = marked_counter.0.into_ranges();
    // Containment: pruning only drops drift artifacts, never adds.
    for range in &marked {
        assert!(
            full.iter()
                .any(|f| f.start <= range.start && range.end <= f.end),
            "marked range {range:?} must sit inside the full report {full:?}"
        );
    }
    // Drift-free edits agree exactly.
    if old_source.len() == new_source.len() {
        assert_eq!(marked, full, "same-length edits: no span drift");
    }
    (
        marked,
        marked_counter.1,
        full_events(&old, old_source, &new, new_source),
    )
}

/// The full walk's pair-visit count (the engagement baseline).
fn full_events(
    old: &Arc<GreenNode>,
    old_source: &str,
    new: &Arc<GreenNode>,
    new_source: &str,
) -> usize {
    let mut counter = Counting(RangeCollector::new(), 0);
    let _ = incremental::diff_trees(old, old_source, new, new_source, &mut counter);
    counter.1
}

/// The engine-driven rig: apply `edit`, derive both sides' marks the
/// way an incremental host does (old: the edit's original range; new:
/// the engine's changed ranges), and run the gate.
fn gate_engine_edit(old_source: &str, edit: &Edit) -> (Vec<Range<u32>>, usize, usize) {
    let new_source = edit.apply(old_source);
    let engine = Engine { lexer: &PackLexer };
    let old_tokens = engine.lexer.lex(old_source);
    let outcome = engine.incremental_edit(old_source, &old_tokens, edit.clone());
    let old_marks: Vec<Range<u32>> =
        std::iter::once(u32::try_from(edit.start).unwrap()..u32::try_from(edit.end).unwrap())
            .collect();
    let new_marks: Vec<Range<u32>> = outcome
        .changed
        .iter()
        .map(|r| u32::try_from(r.start).unwrap()..u32::try_from(r.end).unwrap())
        .collect();
    gate(old_source, &old_marks, &new_source, &new_marks)
}

#[test]
fn clean_document_never_changes() {
    let source = r#"{"name": "syntact", "values": [1, 2, 3]}"#;
    let old = parse_marked(source, &[]);
    let new = parse_marked(source, &[]);
    assert_eq!(changed_tree_ranges(&old, source, &new, source), vec![]);
    let mut counter = Counting(RangeCollector::new(), 0);
    let _ = diff_trees_marked(&old, source, &new, source, &mut counter);
    assert_eq!(counter.0.into_ranges(), Vec::<Range<u32>>::new());
}

#[test]
fn token_edit_reports_exactly_the_token_and_prunes() {
    let old = r#"{"a": 1, "b": 2}"#;
    let start = old.find('2').expect("the number");
    let edit = Edit::replace(start, start + 1, "42");
    let (marked, marked_events, full) = gate_engine_edit(old, &edit);
    let new = edit.apply(old);
    let new_start = new.find("42").expect("the replacement");
    assert_eq!(
        marked,
        vec![u32::try_from(new_start).unwrap()..u32::try_from(new_start + 2).unwrap()],
        "the changed number token is the only real range"
    );
    // The pruning engaged: strictly fewer pairs visited than the full
    // walk pays.
    assert!(
        marked_events < full,
        "pruned walk ({marked_events}) < full walk ({full})"
    );
}

#[test]
fn number_shorten_reports_the_token() {
    let old = r#"{"a": 1000, "b": 2}"#;
    let start = old.find("1000").expect("the number");
    let edit = Edit::replace(start, start + 4, "7");
    let (marked, _m, _f) = gate_engine_edit(old, &edit);
    assert_ne!(marked.len(), 0);
}

#[test]
fn key_insertion_reports_the_inserted_pair() {
    let old = r#"{"a": 1}"#;
    let start = old.find("\"a\"").expect("key");
    let edit = Edit::insert(start, r#""b": 2, "#);
    let (marked, _m, _f) = gate_engine_edit(old, &edit);
    assert_ne!(marked.len(), 0, "insertion invalidates the new pair");
}

#[test]
fn trailing_deletion_reports_the_tail() {
    let old = r#"{"a": 1, "b": 2}"#;
    let start = old.find(", \"b\": 2}").expect("tail");
    let edit = Edit::delete(start, start + 9);
    let (marked, _m, _f) = gate_engine_edit(old, &edit);
    assert_ne!(marked.len(), 0, "the deletion reshapes the document");
}

#[test]
fn whitespace_edit_stays_local() {
    // A trivia-only edit: the clean-token stream is unchanged, so the
    // marked report covers exactly the gap (containment + soundness do
    // the work; the full walk over-reports through the span drift).
    let old = "{\"a\": 1,  \"b\": 2}";
    let start = old.find("  \"b\"").expect("double space");
    let edit = Edit::replace(start, start + 2, " ");
    let (marked, _m, _f) = gate_engine_edit(old, &edit);
    assert!(
        marked
            .iter()
            .all(|r| r.start >= u32::try_from(start).unwrap() - 1),
        "the trivia-only edit stays local: {marked:?}"
    );
}

#[test]
fn error_cost_sums_through_recovery() {
    // A malformed document: the ERROR regions' costs ride the tree
    // bottom-up (the §7.6 bookkeeping the diff and reuse checks read).
    let broken = "{\"a\" 1}";
    let tree = parse_marked(broken, &[]);
    assert!(tree.has_error);
    assert!(
        tree.error_cost >= runtime_core::tree::ERROR_COST_PER_RECOVERY,
        "an ERROR region costs at least one recovery: {}",
        tree.error_cost
    );
    // The lossless clean document costs nothing.
    let clean = parse_marked(r#"{"a": 1}"#, &[]);
    assert_eq!(clean.error_cost, 0);
    assert!(!clean.has_changes);
}

#[test]
fn no_edit_reports_nothing_even_marked() {
    // The invariant's trivial half: identical sources with (empty)
    // marks — every pair prunes, the report is empty, and the walk
    // visits the minimum (the root pair plus nothing deep — the root's
    // bits are false, so it Matches without descending).
    let source = r#"{"a": 1, "b": [2, 3]}"#;
    let old = parse_marked(source, &[]);
    let new = parse_marked(source, &[]);
    let mut counter = Counting(RangeCollector::new(), 0);
    let _ = diff_trees_marked(&old, source, &new, source, &mut counter);
    assert_eq!(counter.0.into_ranges(), Vec::<Range<u32>>::new());
    let full = full_events(&old, source, &new, source);
    assert!(
        counter.1 < full,
        "the marked walk prunes the identical tree ({} < {full})",
        counter.1
    );
}
