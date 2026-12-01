//! Missing-marker emission at engine recovery sites (roadmap §7.5 TDD).
//!
//! Plan line pinned: §7.5 *"Missing mandatory items become **missing
//! markers** with empty spans at `prev_token_end` (biome/ruff)."* The
//! tree layer already consumes such markers — the [`runtime_core::
//! MISSING_KIND`] sentinel rides [`runtime_core::tree::
//! ERROR_COST_PER_MISSING`], renders zero-width, and the pack-LSP
//! outline squiggles it — but the engine never produced one: its
//! EOF/sync-protected recovery branch closed an empty ERROR node
//! instead. These tests pin the producer half: at a site where the
//! mandatory expected token is absent (end of input, or an enclosing
//! closer the sync set protects), the engine emits a zero-width
//! [`runtime_core::MISSING_KIND`] token event at `prev_token_end` —
//! no empty ERROR wrap — while the diagnostics contract (one
//! [`runtime_core::events::Event::Error`] + one
//! [`runtime_core::diagnostic::ErrorSite`], the mismatch-point
//! expectation) stays exactly as the expected-set suite pins it.

use std::ops::Range;
use std::sync::Arc;

use descent::{Desc, Pat, RuleDesc, Run, green_tree, mine, parse_events, parse_events_with};
use runtime_core::diagnostic::RepairProvenance;
use runtime_core::events::Event;
use runtime_core::input::Source;
use runtime_core::tree::{ERROR_COST_PER_MISSING, GreenChild, GreenNode};

// Kinds (dense, pack-style numbering).
const STRING: u16 = 3;
const COLON: u16 = 12;
const COMMA: u16 = 13;

/// The descriptor grammar under test: `pair = STRING COLON`, document =
/// `(pair)*` with a `Recover` last resort — the same shape the
/// expected-set suite pins, one rule whose tail mismatch is the
/// missing-item site.
fn pair_desc() -> Desc {
    Desc {
        rules: vec![RuleDesc {
            node_kind: 2,
            body: Pat::Seq(vec![Pat::Tok(STRING), Pat::Tok(COLON)]),
            sync: vec![COMMA],
            insert: Vec::new(),
            fragile: false,
            margin: None,
            mode_hook: None,
            reuse: false,
        }],
        exprs: vec![],
        start: Pat::Rep(Box::new(Pat::Alt(vec![Pat::Rule(0), Pat::Recover]))),
    }
}

/// Lex `source` into a `(kind, range)` feed: `"…"` → `STRING`, `,` →
/// `COMMA` (the sync kind the grammar protects), whitespace skipped
/// (trivia flows through the gap records), any other byte → its byte
/// value as the kind.
fn lex(source: &str) -> Vec<(u16, Range<u32>)> {
    let bytes = source.as_bytes();
    let mut feed = Vec::new();
    let mut pos = 0_usize;
    while pos < bytes.len() {
        let start = pos;
        let kind = match bytes[pos] {
            b' ' | b'\t' | b'\r' | b'\n' => {
                pos += 1;
                continue;
            }
            b'"' => {
                pos += 1;
                while pos < bytes.len() && bytes[pos] != b'"' {
                    pos += 1;
                }
                pos = (pos + 1).min(bytes.len());
                STRING
            }
            b',' => {
                pos += 1;
                COMMA
            }
            c => {
                pos += 1;
                u16::from(c)
            }
        };
        feed.push((kind, (start as u32)..(pos as u32)));
    }
    feed
}

fn engine_tree(run: &Run, source: &str) -> Arc<GreenNode> {
    green_tree(run, source, 1, 14).expect("tree integration never fails structurally")
}

/// The EOF site: `COLON` is mandatory and the feed is exhausted — the
/// missing item becomes a zero-width marker at `prev_token_end`, and
/// the empty ERROR node it used to close is gone.
#[test]
fn missing_mandatory_item_becomes_a_marker_at_eof() {
    let source = "\"a\"";
    let run = parse_events(&pair_desc(), &lex(source), source);
    assert_eq!(run.errors, 1, "a missing item is still one error");
    assert_eq!(
        run.events
            .iter()
            .filter(|event| matches!(event, Event::Error { .. }))
            .count(),
        1,
        "the diagnostics contract keeps its single Event::Error"
    );
    let marker = run.events.iter().any(|event| {
        matches!(
            event,
            Event::Token {
                kind: runtime_core::MISSING_KIND,
                ..
            }
        )
    });
    assert!(marker, "the missing COLON becomes a MISSING_KIND token");
    assert!(
        !run.events.iter().any(|event| matches!(
            event,
            Event::Start {
                kind: runtime_core::ERROR_KIND,
                ..
            }
        )),
        "no empty ERROR node wraps a missing item"
    );
    let marker_range = run
        .tokens
        .iter()
        .find(|(kind, _)| *kind == runtime_core::MISSING_KIND)
        .map(|(_, range)| range.clone())
        .expect("the marker has a clean-range entry");
    assert_eq!(
        marker_range,
        3..3,
        "empty span at prev_token_end (the end of the STRING literal)"
    );
    let site = &run.error_sites[0];
    assert_eq!(
        site.provenance,
        RepairProvenance::SyncResync,
        "the site keeps its sync-fallback provenance"
    );
    assert!(site.at_eof, "the feed ended before the mandatory item");
    assert!(
        site.expected.contains(COLON),
        "the site expects the missing kind"
    );
}

/// The sync-protected site: the offending token is an enclosing closer
/// the sync set protects — it is not consumed, and the missing item
/// becomes a marker at `prev_token_end` (the marker owns no bytes, so
/// the closer stays available to the enclosing construct).
#[test]
fn missing_item_marker_at_a_sync_site_leaves_the_closer() {
    let source = "\"a\" ,";
    let run = parse_events(&pair_desc(), &lex(source), source);
    assert_eq!(run.errors, 1);
    let marker_range = run
        .tokens
        .iter()
        .find(|(kind, _)| *kind == runtime_core::MISSING_KIND)
        .map(|(_, range)| range.clone())
        .expect("marker at the sync site");
    assert_eq!(marker_range, 3..3, "marker at prev_token_end");
    assert!(
        !run.tokens.iter().any(|(kind, _)| *kind == COMMA),
        "the sync-protected closer is not consumed by the marker"
    );
}

/// The §10.2 fused run must equal the generic run byte for byte — the
/// marker rides the shared `recover` path, so the fused dispatch emits
/// the identical stream (`tests/superinstr.rs` discipline).
#[test]
fn fused_superinstruction_run_emits_the_same_marker() {
    let source = "\"a\"";
    let mined = mine(&[&lex(source)], 1, 16);
    let generic = parse_events(&pair_desc(), &lex(source), source);
    let fused = parse_events_with(&pair_desc(), &lex(source), source, Some(&mined));
    assert_eq!(generic, fused, "the fused run is the generic run");
}

/// Through the tree integration the marker is a zero-width MISSING
/// leaf: the render stays byte-faithful (the marker owns no bytes) and
/// the tree carries exactly one missing-token cost
/// ([`ERROR_COST_PER_MISSING`]).
#[test]
fn marker_tree_is_lossless_and_carries_the_missing_cost() {
    let source = "\"a\"";
    let run = parse_events(&pair_desc(), &lex(source), source);
    let tree = engine_tree(&run, source);
    assert_eq!(
        tree.render(&Source::from_str_unchecked(source)),
        source,
        "byte-faithful: a missing marker renders as nothing"
    );
    assert_eq!(
        tree.error_cost, ERROR_COST_PER_MISSING,
        "one missing token, tree-sitter's 110"
    );
    let mut markers = 0_usize;
    let mut stack = vec![&*tree];
    while let Some(node) = stack.pop() {
        for child in &node.children {
            match child {
                GreenChild::Node(sub) => stack.push(&**sub),
                GreenChild::Token { kind, text_len } => {
                    if *kind == runtime_core::MISSING_KIND {
                        markers += 1;
                        assert_eq!(*text_len, 0, "the marker is zero-width");
                    }
                }
            }
        }
    }
    assert_eq!(markers, 1, "exactly one marker leaf in the tree");
}
