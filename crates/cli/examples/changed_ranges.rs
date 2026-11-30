//! Example: the §7.6 per-node error/recovery bookkeeping and the change
//! marks — "`error_cost: u32` and `has_changes` bit maintained bottom-up
//! — exactly the fields tree-sitter's changed-range diff and reuse
//! checks consume" (roadmap §7.6).
//!
//! The walk: parse a document carrying an ERROR region, print its
//! bottom-up cost; then run an incremental edit through the reuse
//! engine, rebuild both trees with the §7.6 change marks (the old tree
//! with the edit's original range, the new tree with the engine's
//! changed ranges), and diff them — the marked walk prunes everything
//! outside the edit and reports the same ranges the full walk does.
//!
//! Run: `cargo run -p cli --example changed_ranges`

use std::ops::Range;
use std::sync::Arc;

use incremental::{Edit, Engine, Lexer, RangeCollector, diff_trees, diff_trees_marked};
use packs_json::reference::{self, ROOT_KIND};
use runtime_core::events::{self, Event};
use runtime_core::input::Source;
use runtime_core::sink::TriviaRecord;
use runtime_core::sink::drive_sink;
use runtime_core::tree::{GreenNode, NodeCache, TreeBuilder};

/// The JSON pack's own clean-token stream, as the reuse engine's lexer.
struct PackLexer;
impl Lexer for PackLexer {
    fn lex(&self, source: &str) -> Vec<(u16, Range<u32>)> {
        let (_, ranges, _) = reference::parse_events(source);
        ranges
    }
}

/// The pack pipeline with the §7.6 change marks: event stream wrapped in
/// the implicit root, gap-covering trivia attached, the builder carrying
/// `marks`.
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
    let len = u32::try_from(source.len()).unwrap_or(u32::MAX);
    let mut trivia = Vec::new();
    let mut cursor = 0_u32;
    for (_, range) in &ranges {
        if range.start > cursor {
            trivia.push(TriviaRecord {
                kind: 14,
                range: cursor..range.start,
                trailing: false,
            });
        }
        cursor = cursor.max(range.end);
    }
    if cursor < len {
        trivia.push(TriviaRecord {
            kind: 14,
            range: cursor..len,
            trailing: true,
        });
    }
    let plain: Vec<Range<u32>> = ranges.iter().map(|(_, r)| r.clone()).collect();
    let src = Source::from_str_unchecked(source);
    let mut builder = TreeBuilder::with_source(Arc::new(NodeCache::new()), &src);
    builder.attach_trivia_owned(trivia);
    builder.with_changed_ranges(marks);
    drive_sink(&output, &plain, &mut builder).expect("drives");
    builder.finish().expect("single root")
}

fn main() {
    // The §7.6 error bookkeeping: a malformed document's ERROR regions
    // cost the tree bottom-up.
    let broken = "{\"a\" 1}";
    let tree = parse_marked(broken, &[]);
    println!(
        "broken doc: error_cost = {} (>= one recovery = {}), has_error = {}",
        tree.error_cost,
        runtime_core::tree::ERROR_COST_PER_RECOVERY,
        tree.has_error
    );
    let clean = parse_marked(r#"{"a": 1}"#, &[]);
    println!("clean doc:  error_cost = {}", clean.error_cost);

    // The §7.6 change marks through an incremental edit.
    let old_source = r#"{"name": "syntact", "n": 42}"#;
    let start = old_source.find("42").expect("fixture number");
    let edit = Edit::replace(start, start + 2, "4180");
    let new_source = edit.apply(old_source);
    let engine = Engine { lexer: &PackLexer };
    let old_tokens = engine.lexer.lex(old_source);
    let outcome = engine.incremental_edit(old_source, &old_tokens, edit.clone());
    println!("\nedit: {old_source} → {new_source}");
    println!("engine changed ranges: {:?}", outcome.changed);

    let old_marks: Vec<Range<u32>> =
        std::iter::once(u32::try_from(edit.start).unwrap()..u32::try_from(edit.end).unwrap())
            .collect();
    let new_marks: Vec<Range<u32>> = outcome
        .changed
        .iter()
        .map(|r| u32::try_from(r.start).unwrap()..u32::try_from(r.end).unwrap())
        .collect();
    let old = parse_marked(old_source, &old_marks);
    let new = parse_marked(&new_source, &new_marks);
    println!(
        "marked subtrees: old root has_changes = {}, new root has_changes = {}",
        old.has_changes, new.has_changes
    );

    let mut marked = Counting(RangeCollector::new(), 0);
    let _ = diff_trees_marked(&old, old_source, &new, &new_source, &mut marked);
    let mut full = Counting(RangeCollector::new(), 0);
    let _ = diff_trees(&old, old_source, &new, &new_source, &mut full);
    println!(
        "marked report: {:?} ({} pairs visited)",
        marked.0.into_ranges(),
        marked.1
    );
    println!(
        "full report:   {:?} ({} pairs visited)",
        full.0.into_ranges(),
        full.1
    );
}

/// A counting collector (the pair-visit witness for both walks).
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
