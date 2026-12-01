//! packs-csv test suite (issue 040, flagship bar): per-family shapes,
//! losslessness, determinism, recovery progress, and per-fixture
//! tolerated-error budgets — mirroring the other packs' discipline.

use std::ops::Range;
use std::sync::Arc;

use pretty_assertions::assert_eq;

use runtime_core::events::{Event, process};
use runtime_core::input::Source;
use runtime_core::tree::{GreenChild, GreenNode};

use crate::kinds;
use crate::reference::parse_events;
use crate::{ROOT_KIND, token_kinds as tk};

/// Embedded corpus: valid CSV families plus malformed inputs with
/// per-fixture tolerated-error budgets.
const CORPUS: &[(&str, usize)] = &[
    // -- valid families -------------------------------------------------
    ("a,b,c\n", 0),              // plain row
    ("a,b", 0),                  // no trailing newline
    ("a\nb\nc\n", 0),            // multiple rows
    ("a,,b\n", 0),               // empty middle field
    (",\n", 0),                  // empty everything
    ("\n", 0),                   // one empty row
    ("\n\n", 0),                 // two empty rows
    ("\"a\",b\n", 0),            // quoted field
    ("\"a,\"\",b\",c\n", 0),     // escaped quotes inside quotes
    ("\"multi\nline\",2\n", 0),  // quoted field spanning lines
    ("a, \"b\" ,c\n", 0),        // stray spaces around fields
    ("\"\",x\n", 0),             // empty quoted field
    ("name,age\nalice,42\n", 0), // header-ish shape
    ("", 0),                     // empty doc
    ("a; b\n", 0),               // semicolon rides the bare run
    // -- malformed with tolerated-error budgets -------------------------
    ("\"unterminated\n", 1),    // unterminated quote consumes to EOF
    ("a,\"broken", 1),          // unterminated quote at EOF
    ("x,\"a\nb\"y,\"c\"\n", 1), // garbage after a quoted field ends
];

/// Build the green tree through the full `parse` integration.
fn tree_for(source: &str) -> Arc<GreenNode> {
    crate::parse(source).expect("tree integration never fails structurally")
}

/// DFS shape of non-trivia tokens (kind, range), anchored at `start` —
/// the subtree's own absolute offset (0 for the root).
fn token_shape(tree: &GreenNode, start: u32) -> Vec<(u16, Range<u32>)> {
    fn walk(node: &GreenNode, out: &mut Vec<(u16, Range<u32>)>, start: u32) {
        // Leaves carry no position; ranges derive from the running cursor.
        let mut cursor = start;
        for child in &node.children {
            match child {
                GreenChild::Node(sub) => walk(sub, out, cursor),
                GreenChild::Token { kind, text_len } => {
                    if *kind != tk::WHITESPACE {
                        let end = cursor.saturating_add(*text_len);
                        out.push((*kind, cursor..end));
                    }
                }
            }
            cursor = cursor.saturating_add(child.text_len());
        }
    }
    let mut out = Vec::new();
    walk(tree, &mut out, start);
    out
}

#[test]
fn valid_corpus_is_lossless_and_error_free() {
    for (source, tolerated) in CORPUS {
        if *tolerated != 0 {
            continue;
        }
        let tree = tree_for(source);
        assert_eq!(
            tree.render(&Source::from_str_unchecked(source)),
            *source,
            "render(parse(x)) == x for {source:?}"
        );
        let (_, _, errors) = parse_events(source);
        assert_eq!(errors, 0, "valid corpus must be error-free: {source:?}");
    }
}

#[test]
fn malformed_corpus_stays_lossless_within_budgets() {
    for (source, tolerated) in CORPUS {
        let tree = tree_for(source);
        assert_eq!(
            tree.render(&Source::from_str_unchecked(source)),
            *source,
            "lossless on {source:?}"
        );
        let (_, _, errors) = parse_events(source);
        assert!(
            errors <= *tolerated,
            "tolerated {tolerated} errors, got {errors} on {source:?}"
        );
        if *tolerated > 0 {
            assert!(errors > 0, "malformed fixture must error: {source:?}");
        }
    }
}

#[test]
fn families_produce_expected_shapes() {
    // A plain row: bare, comma, bare, newline.
    let (_, tokens, errors) = parse_events("a,b\n");
    assert_eq!(errors, 0);
    assert_eq!(
        tokens,
        vec![
            (tk::BARE, 0..1),
            (tk::COMMA, 1..2),
            (tk::BARE, 2..3),
            (tk::NEWLINE, 3..4),
        ]
    );
    // A quoted field with an escaped quote and an embedded comma.
    let (_, tokens, errors) = parse_events("\"a,\"\",b\",c\n");
    assert_eq!(errors, 0);
    assert_eq!(
        tokens,
        vec![
            (tk::QUOTED, 0..8),
            (tk::COMMA, 8..9),
            (tk::BARE, 9..10),
            (tk::NEWLINE, 10..11),
        ]
    );
    // CRLF is one NEWLINE token covering both bytes.
    let (_, tokens, errors) = parse_events("a\r\n");
    assert_eq!(errors, 0);
    assert_eq!(tokens, vec![(tk::BARE, 0..1), (tk::NEWLINE, 1..3)]);
}

#[test]
fn node_shapes_nest_correctly() {
    let tree = tree_for("a,b\nc,d\n");
    assert_eq!(tree.kind, ROOT_KIND);
    let mut node_kinds = Vec::new();
    for child in &tree.children {
        if let GreenChild::Node(sub) = child {
            node_kinds.push(sub.kind);
        }
    }
    assert_eq!(node_kinds, vec![kinds::ROW, kinds::ROW]);
    // Every row holds one FIELD node per comma-separated column.
    let first = tree
        .children
        .iter()
        .find_map(|child| match child {
            GreenChild::Node(sub) if sub.kind == kinds::ROW => Some(sub.clone()),
            _ => None,
        })
        .expect("row node");
    let fields: Vec<u16> = first
        .children
        .iter()
        .filter_map(|child| match child {
            GreenChild::Node(sub) => Some(sub.kind),
            GreenChild::Token { .. } => None,
        })
        .collect();
    assert_eq!(fields, vec![kinds::FIELD, kinds::FIELD]);
    // The row's clean tokens: two bare fields, the comma, and the
    // row-terminating newline.
    // The subtree walk anchors at the row's own absolute start
    // (recovered with node_span — leaves carry no position).
    let anchor = runtime_core::view::node_span(&tree, &first)
        .expect("row span")
        .start;
    assert_eq!(
        token_shape(&first, anchor),
        vec![
            (tk::BARE, 0..1),
            (tk::COMMA, 1..2),
            (tk::BARE, 2..3),
            (tk::NEWLINE, 3..4),
        ]
    );
}

#[test]
fn unterminated_quote_is_one_error_region_to_eof() {
    let source = "a,\"broken\nb\n";
    let (events, tokens, errors) = parse_events(source);
    assert_eq!(errors, 1);
    // The error token swallows everything from the stray quote to EOF.
    let last = tokens.last().expect("error token");
    assert_eq!(*last, (ERROR_MARKER, 2..12));
    let _ = events;
}

/// The error-region token kind (runtime-core sentinel).
const ERROR_MARKER: u16 = runtime_core::ERROR_KIND;

#[test]
fn parsing_is_deterministic() {
    for (source, _) in CORPUS {
        let a = parse_events(source);
        let b = parse_events(source);
        assert_eq!(a.0, b.0, "events deterministic for {source:?}");
        assert_eq!(a.1, b.1, "ranges deterministic for {source:?}");
        assert_eq!(a.2, b.2, "error count deterministic for {source:?}");
        assert_eq!(tree_for(source), tree_for(source), "tree deterministic");
    }
}

#[test]
fn recovery_always_makes_progress() {
    // Unterminated quotes at every position still terminate.
    let source = "\"a\n\"b\n\"c\n";
    let (_, _, errors) = parse_events(source);
    assert!(errors >= 1);
    assert_eq!(
        tree_for(source).render(&Source::from_str_unchecked(source)),
        source
    );
}

#[test]
fn events_validate_through_process() {
    for (source, _) in CORPUS {
        let (events, _, _) = parse_events(source);
        let mut wrapped = Vec::with_capacity(events.len() + 2);
        wrapped.push(Event::Start {
            kind: ROOT_KIND,
            forward_parent: None,
        });
        wrapped.extend(events);
        wrapped.push(Event::Finish);
        assert!(process(&wrapped).is_ok(), "balanced stream for {source:?}");
    }
}

#[test]
fn diag_messages_match_their_seven75_details() {
    // Roadmap §7.5: the expected set renders "expected one of `;`, `}`,
    // end of input" — biome's expected_token_any format. Every static
    // message must equal the composition of its structured detail
    // through the shared renderer (hand-written texts cannot drift),
    // and every diagnostic index the parser emits must resolve.
    use runtime_core::diagnostic::render_detail;
    for (diag, detail) in crate::reference::DIAG_DETAILS.iter().enumerate() {
        assert_eq!(
            crate::reference::error_message(diag as u32),
            render_detail(detail),
            "diag {diag}"
        );
    }
    for (source, _) in CORPUS {
        let (events, _, _) = crate::reference::parse_events(source);
        for event in &events {
            if let runtime_core::events::Event::Error { diag } = *event {
                assert!(
                    crate::reference::error_detail(diag).is_some(),
                    "diag {diag} unresolvable on {source:?}"
                );
            }
        }
    }
}

// ---------------------------------------------------------------------------
// The lex-mode facet (§9.3's "lexer mode stack" data): one contract,
// two engines — the mode-lexer view agrees with the reference parse.

/// The reference parse's QUOTED-region runs in the facet's mirror: the
/// opening quote is scanned in the base mode (the push applies after
/// the match), and the closing quote is scanned IN the pushed mode (the
/// pop applies after it) — so a quoted token maps to `[start+1, end)`.
/// An unterminated-quote error region runs to EOF with no closing
/// quote; the facet takes the same boundary.
fn reference_quoted_bodies(source: &str) -> Vec<(u32, u32)> {
    let (_, tokens, _) = parse_events(source);
    tokens
        .iter()
        .filter(|(kind, range)| match kind {
            k if *k == tk::QUOTED => range.len() >= 2,
            // Unterminated-quote regions only: the pack's other error
            // shape (junk after a field) never starts at a quote.
            k if *k == runtime_core::ERROR_KIND => {
                range.start != u32::MAX
                    && usize::try_from(range.start)
                        .is_ok_and(|start| source.as_bytes().get(start) == Some(&b'"'))
            }
            _ => false,
        })
        .map(|(_, range)| (range.start + 1, range.end))
        .collect()
}

/// The facet's pushed-mode runs (the depth ≥ 2 spans, flattened).
fn facet_quoted_runs(source: &str) -> Vec<(u32, u32)> {
    crate::modes::mode_spans(source)
        .into_iter()
        .filter(|(_, mode, depth)| *depth >= 2 && *mode == 1)
        .map(|(range, _, _)| (range.start, range.end))
        .collect()
}

#[test]
fn the_mode_view_agrees_with_the_reference_quoted_regions() {
    // Valid families from the corpus: terminated quotes (including
    // `""` escapes and line-spanning quotes), empty fields, and an
    // unterminated quote — one contract, two engines, byte for byte.
    for (source, budget) in CORPUS {
        let reference = reference_quoted_bodies(source);
        let facet = facet_quoted_runs(source);
        assert_eq!(
            facet, reference,
            "the mode view must equal the reference QUOTED bodies on {source:?}"
        );
        let _ = budget; // the tolerated-error budget belongs to the parse suites
    }
}

#[test]
fn the_mode_view_names_its_modes_in_id_order() {
    assert_eq!(crate::modes::MODE_NAMES, ["csv", "quoted"]);
    // The timeline's mode ids never exceed the declared table.
    for (source, _) in CORPUS {
        for (_, mode, depth) in crate::modes::mode_spans(source) {
            assert!(
                usize::from(mode) < crate::modes::MODE_NAMES.len(),
                "mode {mode} is undeclared on {source:?}"
            );
            assert!(depth >= 1, "the base mode alone is depth 1");
        }
    }
}

#[test]
fn an_unterminated_quote_stays_in_the_pushed_mode_to_eof() {
    let source = "a,\"bcd";
    let spans = crate::modes::mode_spans(source);
    let last = spans.last().expect("non-empty source has spans");
    assert_eq!(
        (last.0.start, last.0.end),
        (3, 6),
        "the pushed mode runs to EOF"
    );
    assert_eq!((last.1, last.2), (1, 2), "mode 1 at depth 2");
}
