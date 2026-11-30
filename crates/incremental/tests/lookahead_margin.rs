//! The lookahead-margin gate on the reuse engine (TDD): §7.7 step 4's
//! lezer predicate + §5.4 row 3's `margin` annotation.
//!
//! Plan lines pinned (docs/architecture-and-roadmap.md):
//! - §7.7 step 4 (the reuse predicate list): "…`end +
//!   recorded_lookahead_margin < fragment.to` (lezer)" — the one
//!   predicate the region seam never consumed: a region whose parse
//!   peeked past its own tokens is only reusable while the edit stays
//!   clear of the peeked window;
//! - §2.8 (lezer's recorded lookahead margins): "when a reduction's
//!   lookahead exceeded the 25-char margin, the node records a per-node
//!   `lookAhead` prop; reuse requires `end + lookAhead < fragment.to`";
//! - §5.4 row 3: "`@reuse`, `@fragile`, `margin`, `context_key` |
//!   incremental compiler | statement/block-level reuse, 25-char
//!   margin" — `@reuse`/`@fragile`/`context_key` shipped (the surface
//!   key, the fragile gate, the region-switch context hash); `margin`
//!   is the row's remaining datum: the declared lookahead extent a
//!   host records for a reused region.
//!
//! The gate: the host supplies the reused region's boundary (`end`, one
//! past its last consumed token) and the recorded lookahead extent (the
//! conservative v0 reading of the declared `margin`, which over-refuses
//! only inside the declared window and is therefore sound). An edit
//! whose window intrudes into `[end, end + margin)` refuses the reuse
//! credit ([`Rejection::LookaheadMargin`], hit/reuse counters zeroed)
//! while the returned stream stays fresh-lex-identical (the issue 030
//! equivalence gate): the caller drops the old region tree and parses
//! the region fresh. The gate earns its keep exactly where the token
//! machinery cannot see the damage — a whitespace-only edit inside the
//! peeked gap leaves every token kind and span intact (the plain region
//! edit would credit it), but the region's parse consumed those bytes
//! as lookahead, so a reparse could shape the region differently.

use std::ops::Range;

use incremental::{ContextHash, Edit, Engine, Lexer, Rejection};
use packs_json::kinds as jk;
use packs_json::reference::token_kinds as jt;

/// A real hand lexer over the JSON pack's kind constants (the
/// `fragile_gate.rs` fixture — lexes any substring deterministically).
struct JsonPackLexer;
impl Lexer for JsonPackLexer {
    fn lex(&self, source: &str) -> Vec<(u16, Range<u32>)> {
        let bytes = source.as_bytes();
        let mut out: Vec<(u16, Range<u32>)> = Vec::new();
        let mut pos: usize = 0;
        while pos < bytes.len() {
            let start = pos;
            let kind = match bytes[pos] {
                b' ' | b'\t' | b'\r' | b'\n' => {
                    pos += 1;
                    continue;
                }
                b'{' => jt::LBRACE,
                b'}' => jt::RBRACE,
                b'[' => jt::LBRACK,
                b']' => jt::RBRACK,
                b':' => jt::COLON,
                b',' => jt::COMMA,
                b'"' => {
                    pos += 1;
                    while pos < bytes.len() && bytes[pos] != b'"' {
                        pos += 1;
                    }
                    pos += 1;
                    jk::STRING
                }
                _ => {
                    while pos < bytes.len()
                        && !matches!(
                            bytes[pos],
                            b' ' | b'\t'
                                | b'\r'
                                | b'\n'
                                | b'{'
                                | b'}'
                                | b'['
                                | b']'
                                | b':'
                                | b','
                                | b'"'
                        )
                    {
                        pos += 1;
                    }
                    jk::NUMBER
                }
            };
            pos += 1;
            out.push((kind, (start as u32)..(pos as u32)));
        }
        out
    }
}

/// The engine under test.
fn engine() -> Engine<'static> {
    static LEXER: JsonPackLexer = JsonPackLexer;
    Engine { lexer: &LEXER }
}

/// The bracket families of the JSON fixture.
fn brackets() -> Vec<(u16, u16)> {
    vec![(jt::LBRACE, jt::RBRACE), (jt::LBRACK, jt::RBRACK)]
}

/// The region source: the reused object subtree `{"n": 42}` (whose
/// parse peeked past its closing brace — the trailing-comma lookahead),
/// a whitespace gap the peek ran over, then the enclosing stream's
/// continuation tokens.
const HEAD: &str = "{\"n\": 42}";

/// The peeked gap: 10 bytes of whitespace after the subtree boundary.
const GAP: &str = "          ";

/// The stream's continuation after the gap.
const TAIL: &str = ", \"k\": 1";

/// The old region source: subtree + peeked gap + continuation.
fn old_source() -> String {
    format!("{HEAD}{GAP}{TAIL}")
}

/// The reused region's boundary: one past the subtree's last consumed
/// token (the object's closing brace) — where the peek began.
fn region_end() -> u32 {
    HEAD.len() as u32
}

/// A whitespace-for-whitespace edit at `at`, `at + 3` in the source —
/// token-invisible (the same kinds and spans shift cleanly), which is
/// exactly why the plain region edit credits it.
fn gap_edit(at: usize) -> Edit {
    Edit::replace(at, at + 3, "   ")
}

/// An edit inside the recorded lookahead refuses the reuse credit —
/// the region's parse peeked bytes that just changed — while the plain
/// region edit would have granted it (the token stream is untouched).
#[test]
fn edit_within_the_recorded_margin_refuses() {
    let engine = engine();
    let old = old_source();
    let old_tokens = engine.lexer.lex(&old);
    let start = HEAD.len() + 2; // 2 bytes into the peeked gap
    let edit = gap_edit(start);
    let key = ContextHash::region("json");
    let fresh_source = edit.apply(&old);

    let plain =
        engine.incremental_edit_with_region(&old, &old_tokens, key, edit.clone(), &brackets(), key);
    let gated = engine.incremental_edit_with_region_margin(
        &old,
        &old_tokens,
        key,
        edit,
        &brackets(),
        key,
        region_end(),
        5, // the declared margin: the peek ran 5 bytes past the brace
    );

    assert_eq!(
        plain.rejection, None,
        "the plain region edit credits the token-invisible edit"
    );
    assert!(
        plain.stats.fast_path_hits >= 1,
        "the plain region edit's fast path hits: {}",
        plain.stats.fast_path_hits
    );
    assert_eq!(
        gated.rejection,
        Some(Rejection::LookaheadMargin),
        "the recorded-lookahead predicate refuses the region"
    );
    assert_eq!(
        gated.stats.fast_path_hits, 0,
        "no fast-path credit inside the peeked window"
    );
    assert_eq!(
        gated.stats.reused_tokens, 0,
        "no reuse credit inside the peeked window"
    );
    assert_eq!(
        gated.tokens, plain.tokens,
        "the refusal only drops the credit — the stream is unchanged"
    );
    let fresh = engine.lexer.lex(&fresh_source);
    assert_eq!(gated.tokens, fresh, "the stream stays the fresh lex");
}

/// An edit beyond the recorded margin leaves the peeked bytes
/// untouched: the gate adds nothing and the region edit stands.
#[test]
fn edit_beyond_the_recorded_margin_reuses() {
    let engine = engine();
    let old = old_source();
    let old_tokens = engine.lexer.lex(&old);
    let start = HEAD.len() + 7; // 7 bytes past the brace — beyond 5
    let edit = gap_edit(start);
    let key = ContextHash::region("json");

    let plain =
        engine.incremental_edit_with_region(&old, &old_tokens, key, edit.clone(), &brackets(), key);
    let gated = engine.incremental_edit_with_region_margin(
        &old,
        &old_tokens,
        key,
        edit,
        &brackets(),
        key,
        region_end(),
        5,
    );

    assert_eq!(gated, plain, "beyond the margin the gate is transparent");
    assert_eq!(gated.rejection, None);
    assert!(
        gated.stats.fast_path_hits >= 1,
        "the clear region reuses: {}",
        gated.stats.fast_path_hits
    );
}

/// A zero recorded lookahead is inert — no peeked window, nothing to
/// guard (the un-annotated default: the host records nothing).
#[test]
fn zero_recorded_lookahead_is_inert() {
    let engine = engine();
    let old = old_source();
    let old_tokens = engine.lexer.lex(&old);
    let start = HEAD.len() + 2;
    let edit = gap_edit(start);
    let key = ContextHash::region("json");

    let plain =
        engine.incremental_edit_with_region(&old, &old_tokens, key, edit.clone(), &brackets(), key);
    let gated = engine.incremental_edit_with_region_margin(
        &old,
        &old_tokens,
        key,
        edit,
        &brackets(),
        key,
        region_end(),
        0,
    );

    assert_eq!(gated, plain, "no recorded margin — the gate is transparent");
    assert_eq!(gated.rejection, None);
}

/// The region-switch refusal composes with the margin refusal: the
/// switch (the stronger, more specific predicate) already refused, and
/// the margin gate does not overwrite it.
#[test]
fn the_switch_refusal_wins_over_the_margin_refusal() {
    let engine = engine();
    let old = old_source();
    let old_tokens = engine.lexer.lex(&old);
    let start = HEAD.len() + 2;
    let edit = gap_edit(start);

    let both = engine.incremental_edit_with_region_margin(
        &old,
        &old_tokens,
        ContextHash::region("json"),
        edit,
        &brackets(),
        ContextHash::region("toml"),
        region_end(),
        5,
    );

    assert_eq!(
        both.rejection,
        Some(Rejection::RegionSwitch),
        "the switch refusal stands"
    );
    assert_eq!(both.stats.fast_path_hits, 0);
}
