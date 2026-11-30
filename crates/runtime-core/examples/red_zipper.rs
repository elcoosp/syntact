//! Example: the red-layer zipper cursor (roadmap §7.6: *"Red layer:
//! RA-style refcounted zipper cursor (parent/index/offset), created on
//! traversal, freed at rc 0 — the default and cheapest view"*, and the
//! §8 sketch's `parsed.tree().red()` `SyntaxNode` cursor view).
//!
//! The walk: parse a malformed JSON document (the recovery wraps the
//! unplaceable region in an ERROR-flagged subtree), then navigate with
//! O(1) cursor steps instead of green-side re-walks — descend to the
//! recovery region, step back up through parents to the root, and read
//! token leaves' spans from the accumulated offsets. The pack-LSP
//! outline is the canonical consumer: it squiggles ERROR and MISSING
//! spans from exactly these links (the descent engine's §7.5 missing
//! markers flow through the same zipper — see the CLI's
//! `missing_markers` example for the engine-side walk).
//!
//! Run: `cargo run -p runtime-core --example red_zipper`

use runtime_core::view::RedNode;

fn main() {
    let document = "{\"a\": @}";
    let tree = packs_json::parse(document).expect("parses");

    // Anchor the cursor at the root and descend — one refcounted link
    // per step, each carrying (parent, index, offset).
    let root = RedNode::new(&tree);
    println!("root: {root:?}");

    // Descend to the first ERROR node the way a typed view or LSP
    // outline would: children in source order, checking flags.
    let mut queue = vec![root.clone()];
    let mut first_error = None;
    while let Some(node) = queue.pop() {
        if first_error.is_none() && node.is_error() {
            first_error = Some(node.clone());
        }
        for child in node.children() {
            queue.push(child);
        }
    }
    let Some(error_node) = first_error else {
        println!("no recovery region (unexpected)");
        return;
    };
    println!("recovery region: {error_node:?}");

    // O(1) parent chain — the green side would re-walk per query.
    let mut depth = 0_usize;
    let mut cursor = Some(error_node.clone());
    while let Some(node) = cursor {
        println!(
            "  up {depth}: kind={} index={} offset={} span={:?} has_error={}",
            node.kind(),
            node.index(),
            node.offset(),
            node.span(),
            node.has_error(),
        );
        cursor = node.parent();
        depth += 1;
    }

    // O(1) sibling steps: the ERROR node's enclosing pair's token
    // children carry their spans from the same accumulated offsets
    // (zero-width leaves — the synthesized EOF, the §7.5 missing
    // markers — report empty ranges at their position).
    if let Some(parent) = error_node.parent() {
        for (kind, range) in parent.tokens() {
            let text = &document[range.start as usize..range.end as usize];
            println!("  sibling token kind={kind} span={range:?} text={text:?}");
        }
    }
}
