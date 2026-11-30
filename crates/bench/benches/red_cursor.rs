//! Criterion suite for the red-layer zipper cursor (roadmap §7.6): the
//! [`runtime_core::view::RedNode`] navigation seam — full descent, and
//! the O(1) parent/sibling/span queries the pack-LSP outline and typed
//! views run per position. Pairs with `green_cursor.rs` (the
//! forward-only event walk) — the zipper trades the zero-allocation
//! stream for re-usable navigation state.

use criterion::{Criterion, criterion_group, criterion_main};
use packs_json::parse;
use runtime_core::view::{RedNode, node_span, walk};

/// Count every reachable cursor node (mirrors what a typed-view
/// consumer does: descend, project, ascend) plus one span query per
/// node — the span comes free from the carried offset.
fn zipper_descent(tree: &std::sync::Arc<runtime_core::tree::GreenNode>) -> usize {
    let mut visited = 0_usize;
    let mut stack = vec![RedNode::new(tree)];
    while let Some(node) = stack.pop() {
        visited += usize::from(node.span().end > node.span().start || node.text_len() == 0);
        for child in node.children() {
            stack.push(child);
        }
    }
    visited
}

/// The green-side equivalent: a full walk per span query — what a
/// consumer paid before the zipper existed ([`node_span`] recomputes
/// the range in O(subtree) per query).
fn green_spans_via_rewalk(tree: &std::sync::Arc<runtime_core::tree::GreenNode>) -> usize {
    let mut visited = 0_usize;
    for event in walk(tree) {
        if let runtime_core::view::WalkEvent::Enter(node) = event {
            let _ = node_span(tree, node);
            visited += 1;
        }
    }
    visited
}

fn red_cursor(c: &mut Criterion) {
    for (source, name) in [
        (bench::small_document(), "small"),
        (bench::medium_document(), "medium"),
        (bench::steady_state_document(), "steady"),
    ] {
        let tree = parse(&source).expect("parses");
        c.bench_function(&format!("view/red_zipper_descent/{name}"), |b| {
            b.iter(|| zipper_descent(&tree));
        });
        c.bench_function(&format!("view/red_span_rewalk_baseline/{name}"), |b| {
            b.iter(|| green_spans_via_rewalk(&tree));
        });
    }
}

criterion_group!(benches, red_cursor);
criterion_main!(benches);
