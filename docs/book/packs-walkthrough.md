# Pack walkthrough

A pack is a self-contained parser crate. Its pieces:

- `src/lib.rs` — the crate entry (`parse`) with the dense `kinds` /
  `token_kinds` tables embedded: the pack's grammar is the code itself,
  not a separate `.kdl` file (the gir surface is for grammar packages —
  see `syntact build`).
- `src/reference.rs` — the hand-written parser on the event protocol.
  It is the differential oracle: generated parsers are conformance-
  tested against it (issue 021).

## The contract

A reference parser is judged by four gates (the harness runs them over
the JSON corpus; the other packs enforce the same gates in their own
test suites):

1. **Losslessness** — `render(parse(x)) == x` for every corpus
   document, recovery included.
2. **Determinism** — same input, same tree, always.
3. **Recovery discipline** — every syntax error is followed by an
   `ERROR_KIND` node, and parsing continues at the next sync token.
4. **Event balance** — the wrapped stream validates through
   `events::process` (no exit underflow, no unclosed enter).

The recipe from [getting started](getting-started.md) exercises gate 1
end to end:

```rust
// Recipe: parse JSON and walk the green tree.
//
// The end-to-end pack pipeline in six lines: `packs_json::parse`
// returns the green tree; rendering it reproduces the source
// byte-faithfully (losslessness), and the leaf walk shows how trivia
// and tokens interleave in DFS order. Token leaves carry no position —
// the §7.6 interning substrate — so the walk derives every range from
// its running cursor, and interned subtrees report each occurrence's
// own offsets.

use std::ops::Range;
use std::sync::Arc;

use runtime_core::input::Source;
use runtime_core::tree::{GreenChild, GreenNode};

#[test]
fn parse_and_render_byte_faithfully() {
    let source = r#"{"name": "syntact", "n": 42}"#;
    let tree: Arc<GreenNode> = packs_json::parse(source).expect("lossless parse");

    // Losslessness: concatenating every leaf reproduces the source.
    let input = Source::from_str_unchecked(source);
    assert_eq!(tree.render(&input), source);

    // The leaf walk: clean tokens plus trivia leaves (kind 14) plus the
    // synthesized EOF leaf — trivia never rides token *events*
    // (ADR-008), but the green tree carries it for byte-faithfulness.
    let leaves = flatten(&tree, 0);
    let rendered: String = leaves
        .iter()
        .map(|(_, range)| &source[range.start as usize..range.end as usize])
        .collect();
    assert_eq!(rendered, source);
    let text_leaves = leaves
        .iter()
        .filter(|(kind, _)| *kind != 14 && *kind != runtime_core::EOF_KIND)
        .count();
    assert_eq!(text_leaves, 9, "9 real tokens in the object");
}

/// DFS flatten of a green tree into `(kind, range)` leaves, anchored at
/// the node's own absolute offset `start`. Leaves carry `text_len`, so
/// the walk derives every range from its running cursor.
fn flatten(node: &GreenNode, start: u32) -> Vec<(u16, Range<u32>)> {
    let mut out = Vec::new();
    walk(node, start, &mut out);
    out
}

fn walk(node: &GreenNode, start: u32, out: &mut Vec<(u16, Range<u32>)>) {
    let mut cursor = start;
    for child in &node.children {
        match child {
            GreenChild::Node(inner) => walk(inner, cursor, out),
            GreenChild::Token { kind, text_len } => {
                out.push((*kind, cursor..cursor.saturating_add(*text_len)));
            }
        }
        cursor = cursor.saturating_add(child.text_len());
    }
}
```


## Consuming trees

The green tree is immutable and position-independent. `render` gives
you the source back; `token_ranges` gives the flat `(kind, range)` list
queries and the structural index consume; `node_count`/`token_count`
feed the bench budgets. Because children are `Arc`-shared, incremental
reparsing (next chapter) reuses unchanged subtrees without copying.

Next: [incremental reparsing](incremental.md).
