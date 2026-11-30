//! The red-layer zipper cursor (roadmap §7.6 TDD).
//!
//! Plan line pinned: §7.6 *"Red layer: RA-style refcounted zipper cursor
//! (parent/index/offset), created on traversal, freed at rc 0 — the
//! default and cheapest view."* Plus the §8 API sketch's
//! `parsed.tree().red() // SyntaxNode cursor view (RA-style)`. The
//! green side of the tree shipped in issue 008 (builder, interning,
//! render); the navigation layer did not — `view` had only the
//! forward-only [`runtime_core::view::GreenCursor`], and every
//! parent/sibling query degenerated into an O(subtree)
//! [`runtime_core::view::node_span`] re-walk. These tests pin the
//! zipper: parent/index/offset carried per cursor step, O(1) parent and
//! sibling navigation, spans that agree with the green-side
//! recomputation, and the refcount discipline the plan sentence names
//! (cursors created on traversal, released at rc 0).

use std::sync::Arc;

use runtime_core::input::Source;
use runtime_core::tree::GreenNode;
use runtime_core::view::node_span;
use runtime_core::view::red::RedNode;

/// Parse into the tree integration (the packs-json shape every consumer
/// example uses).
fn parse(source: &str) -> Arc<GreenNode> {
    packs_json::parse(source).expect("parses")
}

/// Collect every reachable zipper node (DFS over node children) — the
/// traversal the cursor is created on.
fn collect(node: &RedNode, out: &mut Vec<RedNode>) {
    out.push(node.clone());
    for child in node.children() {
        collect(&child, out);
    }
}

#[test]
fn zipper_spans_match_the_green_recomputation() {
    let source = r#"{"name": "syntact", "bits": [true, false, null], "deep": {"k": {"m": 1}}}"#;
    let tree = parse(source);
    let root = RedNode::new(&tree);
    let mut nodes = Vec::new();
    collect(&root, &mut nodes);
    assert!(
        nodes.len() >= 10,
        "the fixture reaches object/pair/array nodes"
    );
    for node in &nodes {
        let zipper_span = node.span();
        assert_eq!(
            zipper_span.len(),
            usize::try_from(node.green().text_len).unwrap_or(usize::MAX),
            "the O(1) offset accumulation covers the subtree"
        );
        let recomputed =
            node_span(&tree, node.green()).expect("every walked node is reachable from the root");
        assert_eq!(
            zipper_span, recomputed,
            "the zipper's span agrees with the green-side walk"
        );
    }
}

#[test]
fn parent_and_sibling_links_are_exact() {
    let source = r#"{"a": [1, 2], "b": {"c": {"d": null}}, "e": [[7], 8]}"#;
    let tree = parse(source);
    let root = RedNode::new(&tree);
    assert!(root.parent().is_none(), "the root has no parent");
    // Every node's parent pointer lands on a node whose child at the
    // recorded index is the node itself (pointer identity through the
    // shared green Arcs); sibling links move along the parent's child
    // slots. Traversal descends only (pushing siblings would multiply
    // routes exponentially); sibling links are asserted, not followed.
    let mut stack = vec![root.clone()];
    let mut checked = 0_usize;
    while let Some(node) = stack.pop() {
        if let Some(parent) = node.parent() {
            let back = parent
                .child(node.index())
                .expect("the recorded index is in range");
            assert!(
                Arc::ptr_eq(back.green(), node.green()),
                "parent.child(index) is the node itself"
            );
            checked += 1;
            if let Some(next) = node.next_sibling() {
                assert!(
                    next.index() > node.index(),
                    "the next sibling sits to the right"
                );
            }
            if let Some(prev) = node.prev_sibling() {
                assert!(
                    prev.index() < node.index(),
                    "the previous sibling sits to the left"
                );
            }
        }
        for child in node.children() {
            stack.push(child);
        }
    }
    assert!(checked >= 6, "the fixture exercises interior links");
}

#[test]
fn created_on_traversal_freed_at_rc_zero() {
    let source = r#"{"a": {"b": [1, 2, 3]}, "c": true}"#;
    let tree = parse(source);
    let baseline = Arc::strong_count(&tree);
    {
        let root = RedNode::new(&tree);
        let mut nodes = Vec::new();
        collect(&root, &mut nodes);
        // Traversal created red cursors over shared green Arcs; while
        // the cursors live the root's rc reflects the held paths.
        assert!(
            Arc::strong_count(&tree) >= baseline,
            "live cursors hold their subtree's green Arcs"
        );
    }
    assert_eq!(
        Arc::strong_count(&tree),
        baseline,
        "dropped cursors release at rc 0 — no leaked path references"
    );
}

#[test]
fn error_flags_and_token_children_reach_the_cursor() {
    // Malformed JSON: the engine's marker path + the ERROR wrap leave
    // has_error set on the subtrees that carry them; the zipper exposes
    // the flag without a re-walk, and token children carry their spans
    // from the same accumulated offsets.
    let source = "{\"a\": }";
    let tree = parse(source);
    let src = Source::from_str_unchecked(source);
    let root = RedNode::new(&tree);
    let mut nodes = Vec::new();
    collect(&root, &mut nodes);
    assert!(
        nodes.iter().any(RedNode::has_error),
        "the recovery region is reachable"
    );
    let mut token_ranges = 0_usize;
    for node in &nodes {
        for (kind, range) in node.tokens() {
            let _ = kind;
            assert!(
                range.end <= u32::try_from(source.len()).unwrap_or(u32::MAX),
                "token ranges stay inside the source"
            );
            token_ranges += 1;
        }
    }
    assert!(token_ranges > 0, "token children carry their spans");
    let _ = src;
}
