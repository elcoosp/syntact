//! Rowan-compatible view gates (roadmap §7.6, layout bullet tail).
//!
//! Plan line pinned (docs/architecture-and-roadmap.md §7.6): "a
//! `ThinArc`-based rowan-compatible view is provided for ecosystem
//! compatibility". The seam is [`runtime_core::rowan::to_rowan`]: our
//! interned green tree converts into a rowan `GreenNode` — the
//! `ThinArc` representation the rowan ecosystem consumes — preserving
//! kinds verbatim (u16 raw values, sentinels included) and the
//! byte-faithful text, with token text sliced from the source at
//! derived (per-occurrence) offsets.
//!
//! Run: `cargo test -p runtime-core --features rowan --test rowan_view`

#![cfg(feature = "rowan")]

use std::ops::Range;
use std::sync::Arc;

use runtime_core::events::{Output, Step};
use runtime_core::input::Source;
use runtime_core::rowan::to_rowan;
use runtime_core::sink::drive_sink;
use runtime_core::tree::{NodeCache, TreeBuilder};
use runtime_core::view::WalkEvent;

/// The kinds of our green tree in DFS preorder (nodes and token leaves
/// alike — the rowan `descendants_with_tokens` order).
fn our_preorder_kinds(root: &Arc<runtime_core::tree::GreenNode>) -> Vec<u16> {
    fn go(node: &runtime_core::tree::GreenNode, out: &mut Vec<u16>) {
        out.push(node.kind);
        for child in &node.children {
            match child {
                runtime_core::tree::GreenChild::Node(inner) => go(inner, out),
                runtime_core::tree::GreenChild::Token { kind, .. } => out.push(*kind),
            }
        }
    }
    let mut out = Vec::new();
    go(root, &mut out);
    out
}

/// The rowan tree's kinds in the same DFS preorder (over the green
/// layer directly — no `Language` plumbing needed).
fn rowan_preorder_kinds(green: &rowan::GreenNode) -> Vec<u16> {
    fn go(node: &rowan::GreenNodeData, out: &mut Vec<u16>) {
        out.push(node.kind().0);
        for child in node.children() {
            match child {
                rowan::NodeOrToken::Node(inner) => go(inner, out),
                rowan::NodeOrToken::Token(token) => out.push(token.kind().0),
            }
        }
    }
    let mut out = Vec::new();
    go(green, &mut out);
    out
}

/// The rowan tree's token texts in DFS order (the green-layer walk).
fn rowan_token_texts(green: &rowan::GreenNodeData, out: &mut Vec<String>) {
    for child in green.children() {
        match child {
            rowan::NodeOrToken::Node(inner) => rowan_token_texts(inner, out),
            rowan::NodeOrToken::Token(token) => out.push(token.text().to_owned()),
        }
    }
}

/// A JSON document converts with byte-faithful text and verbatim kinds.
#[test]
fn converted_tree_renders_identically_and_preserves_kinds() {
    let source = r#"{"name": "syntact", "n": 42}"#;
    let tree = packs_json::parse(source).expect("lossless parse");
    let src = Source::from_str_unchecked(source);
    let green = to_rowan(&tree, &src);

    // The ThinArc representation carries the same text (byte-faithful).
    assert_eq!(green.to_string(), source);
    assert_eq!(green.to_string(), tree.render(&src));

    // Kinds map 1:1 (raw u16 values; sentinels ride along verbatim).
    assert_eq!(our_preorder_kinds(&tree), rowan_preorder_kinds(&green));
}

/// Build the four-identical-pairs document through a live `NodeCache` —
/// the pair subtrees share one `Arc` — then convert.
fn repetitive_interned() -> (Arc<runtime_core::tree::GreenNode>, Source<'static>) {
    let mut steps = vec![Step::Enter { kind: 0 }];
    let mut ranges: Vec<Range<u32>> = Vec::new();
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
    let mut builder = TreeBuilder::with_source(cache, &src);
    let mut stream = Vec::new();
    for step in &steps {
        stream.push(match *step {
            Step::Enter { kind } => Output::pack_enter(kind),
            Step::Exit => Output::pack_exit(),
            Step::Token { kind, n_raw } => Output::pack_token(kind, n_raw),
            Step::Error { diag } => Output::pack_error(diag),
        });
    }
    drive_sink(&Output { stream }, &ranges, &mut builder).expect("drives");
    (builder.finish().expect("one root"), src)
}

/// An INTERNED subtree (one `Arc` behind four occurrences) converts at
/// every occurrence with that occurrence's own text: the conversion
/// derives offsets per position, so ecosystem consumers see a
/// well-formed tree even though the source subtree is shared.
#[test]
fn interned_subtree_converts_per_occurrence() {
    let (tree, src) = repetitive_interned();
    let green = to_rowan(&tree, &src);

    // Byte-faithful across the shared occurrences.
    assert_eq!(green.to_string(), "x1x1x1x1");
    // Same shape as ours.
    assert_eq!(our_preorder_kinds(&tree), rowan_preorder_kinds(&green));

    // The shared subtree's tokens appear once per occurrence with that
    // occurrence's own text (per-occurrence offsets, derived).
    let mut token_texts: Vec<String> = Vec::new();
    rowan_token_texts(&green, &mut token_texts);
    assert_eq!(
        token_texts,
        vec!["x", "1", "x", "1", "x", "1", "x", "1", ""],
        "each occurrence contributes its own text; EOF is zero-width"
    );
}

/// Our walk events and the converted rowan tree agree on token order
/// and text for a trivia-carrying document (trivia leaves are ordinary
/// rowan tokens — rowan has no trivia concept).
#[test]
fn trivia_leaves_convert_as_tokens() {
    let source = "a  \n b";
    let tree = packs_json::parse(source).expect("lossless parse");
    let src = Source::from_str_unchecked(source);
    let green = to_rowan(&tree, &src);
    assert_eq!(green.to_string(), source, "trivia text rides the tokens");

    // Our walk's token kinds (DFS) match the rowan token kinds in order.
    let ours: Vec<u16> = runtime_core::view::walk(&tree)
        .filter_map(|event| match event {
            WalkEvent::Token { kind, .. } => Some(kind),
            _ => None,
        })
        .collect();
    let mut theirs: Vec<u16> = Vec::new();
    {
        fn tokens_of(node: &rowan::GreenNodeData, out: &mut Vec<u16>) {
            for child in node.children() {
                match child {
                    rowan::NodeOrToken::Node(inner) => tokens_of(inner, out),
                    rowan::NodeOrToken::Token(token) => out.push(token.kind().0),
                }
            }
        }
        tokens_of(&green, &mut theirs);
    }
    assert_eq!(ours, theirs);
}
