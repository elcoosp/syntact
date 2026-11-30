//! The fragile-region gate on the reuse engine (TDD): §7.7's
//! `!is_fragile` reuse predicate + §5.4 row 3's `@fragile` annotation.
//!
//! Plan lines pinned (docs/architecture-and-roadmap.md):
//! - §7.7 step 4 (the reuse predicate list): "A subtree is reusable
//!   iff all hold … `!has_changes && !is_error && !is_missing &&
//!   !is_fragile`" — the fragile bit is the one predicate the region
//!   seam never consumed: the surface half is pinned by the
//!   gir-syntax suite (`fragile="true"` lowers into
//!   `gir_ir::Rule::fragile`, "speculative-parse boundary"), the
//!   lowering carrier rides the descriptors, and the emitted crate
//!   exports the annotated rule kinds for its hosts — but the reuse
//!   engine accepted a fragile region's token stream unconditionally;
//! - §5.4 row 3: "`@reuse`, `@fragile`, `margin`, `context_key` |
//!   incremental compiler | statement/block-level reuse, 25-char
//!   margin";
//! - §2.8 (lezer strict mode) and tree-sitter's reuse predicate
//!   (§2.2): fragile/speculative boundaries refuse reuse.
//!
//! The gate: a region whose root rule the grammar declares
//! `fragile="true"` never reuses — the reuse credit is refused
//! ([`Rejection::FragileRegion`], hit/reuse counters zeroed) while the
//! returned stream stays fresh-lex-identical (the issue 030 equivalence
//! gate): the refusal is the caller's signal to drop the old region
//! tree and reparse the region fresh — a speculative boundary may hold
//! the alternative interpretation, so splicing its old stream across
//! an edit is exactly the reuse lezer's strict mode forbids.

use std::ops::Range;

use incremental::{ContextHash, Edit, Engine, Lexer, Rejection};
use packs_json::kinds as jk;
use packs_json::reference::token_kinds as jt;

/// A real hand lexer over the JSON pack's kind constants (the
/// `region_gate.rs` fixture — lexes any substring deterministically).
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

/// A single-token edit inside the fixture document.
fn fixture_edit(old: &str) -> Edit {
    let start = old.find("42").expect("fixture number");
    Edit::replace(start, start + 2, "43")
}

/// A fragile region never reuses: the refusal is recorded, the
/// hit/reuse credit is zeroed, and the stream stays fresh-lex-identical.
#[test]
fn fragile_region_refuses_the_reuse_credit() {
    let engine = engine();
    let old = r#"{"name": "syntact", "n": 42}"#;
    let old_tokens = engine.lexer.lex(old);
    let edit = fixture_edit(old);
    let brackets = brackets();

    let granted = engine.incremental_edit_with_region(
        old,
        &old_tokens,
        ContextHash::region("json"),
        edit.clone(),
        &brackets,
        ContextHash::region("json"),
    );
    let refused = engine.incremental_edit_with_region_safety(
        old,
        &old_tokens,
        ContextHash::region("json"),
        edit,
        &brackets,
        ContextHash::region("json"),
        true,
    );

    assert_eq!(
        refused.rejection,
        Some(Rejection::FragileRegion),
        "the fragile predicate refuses the region"
    );
    assert_eq!(
        refused.stats.fast_path_hits, 0,
        "no fast-path credit for a fragile region"
    );
    assert_eq!(
        refused.stats.reused_tokens, 0,
        "no reuse credit for a fragile region"
    );
    assert_eq!(
        refused.tokens, granted.tokens,
        "the refusal only drops the credit — the stream is the fresh lex"
    );
    assert!(
        granted.stats.fast_path_hits >= 1,
        "the un-annotated region reuses"
    );
}

/// A non-fragile region behaves exactly like the plain region edit —
/// the gate adds nothing when the grammar declares no boundary.
#[test]
fn non_fragile_region_keeps_the_region_edit() {
    let engine = engine();
    let old = r#"{"name": "syntact", "n": 42}"#;
    let old_tokens = engine.lexer.lex(old);
    let edit = fixture_edit(old);
    let brackets = brackets();

    let plain = engine.incremental_edit_with_region(
        old,
        &old_tokens,
        ContextHash::region("json"),
        edit.clone(),
        &brackets,
        ContextHash::region("json"),
    );
    let gated = engine.incremental_edit_with_region_safety(
        old,
        &old_tokens,
        ContextHash::region("json"),
        edit,
        &brackets,
        ContextHash::region("json"),
        false,
    );

    assert_eq!(gated, plain, "no declaration — the gate is transparent");
    assert_eq!(gated.rejection, None);
}

/// The fragile refusal composes with the region-switch refusal: the
/// switch (the stronger, more specific predicate) already refused, and
/// the fragile gate does not overwrite it.
#[test]
fn the_switch_refusal_wins_over_the_fragile_refusal() {
    let engine = engine();
    let old = r#"{"name": "syntact", "n": 42}"#;
    let old_tokens = engine.lexer.lex(old);
    let edit = fixture_edit(old);
    let brackets = brackets();

    let both = engine.incremental_edit_with_region_safety(
        old,
        &old_tokens,
        ContextHash::region("json"),
        edit,
        &brackets,
        ContextHash::region("toml"),
        true,
    );

    assert_eq!(
        both.rejection,
        Some(Rejection::RegionSwitch),
        "the switch refusal stands"
    );
    assert_eq!(both.stats.fast_path_hits, 0);
}
