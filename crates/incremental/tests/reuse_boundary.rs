//! The reuse-boundary gate on the reuse engine (TDD): §6.1 pass 9's
//! reuse-boundary selection + §5.4 row 3's `@reuse` annotation.
//!
//! Plan lines pinned (docs/architecture-and-roadmap.md):
//! - §5.4 row 3 (the annotations table): *"`@reuse`, `@fragile`,
//!   `margin`, `context_key` | incremental compiler | statement/block-
//!   level reuse, 25-char margin"* — `@fragile` is consumed by
//!   [`Rejection::FragileRegion`], `margin` by
//!   [`Rejection::LookaheadMargin`], the context key by
//!   [`Rejection::RegionSwitch`]; `@reuse` had no consumer anywhere:
//!   the surface half shipped with issue 030 (`reuse="true"` lowers
//!   into `gir_ir::Rule::reuse`), but no descriptor carried it and the
//!   reuse engine credited every region unconditionally;
//! - §5.3's incremental block, the semantics: *"reuse = [object,
//!   array] // value is cheap; objects/arrays are worth reusing"* —
//!   the declared list is the host's subtree-reuse selection;
//! - §6.1 pass 9: *"Reuse-boundary inference — choose node kinds worth
//!   `parse_state`-stamping"*;
//! - §7.4's shadow-state sketch: `is_reuse_boundary`: bool — valid
//!   entry state for subtree reuse"*.
//!
//! The gate: a region whose root rule the grammar declares
//! `reuse="true"` sits at a declared boundary and keeps the reuse
//! credit; a region rooted elsewhere is the "value is cheap" half of
//! §5.3's comment — its reuse credit is refused
//! ([`Rejection::UndeclaredReuseBoundary`], hit/reuse counters zeroed)
//! while the returned stream stays fresh-lex-identical (the issue 030
//! equivalence gate): the refusal is the caller's signal to reparse the
//! region fresh instead of keying subtree-reuse bookkeeping on it. A
//! declared boundary passes through byte for byte (the gate is inert
//! when the host's region is a declared boundary), and an existing
//! [`Rejection::RegionSwitch`] stands (the stronger, more specific
//! predicate; the fragile gate's discipline).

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

/// A region outside the declared boundaries is not worth reusing: the
/// refusal is recorded, the hit/reuse credit is zeroed, and the stream
/// stays fresh-lex-identical.
#[test]
fn an_undeclared_boundary_refuses_the_reuse_credit() {
    let engine = engine();
    let old = r#"{"name": "syntact", "n": 42}"#;
    let old_tokens = engine.lexer.lex(old);
    let edit = fixture_edit(old);
    let brackets = brackets();

    let credited = engine.incremental_edit_with_region(
        old,
        &old_tokens,
        ContextHash::region("json"),
        edit.clone(),
        &brackets,
        ContextHash::region("json"),
    );
    let refused = engine.incremental_edit_with_region_boundary(
        old,
        &old_tokens,
        ContextHash::region("json"),
        edit,
        &brackets,
        ContextHash::region("json"),
        false,
    );

    assert_eq!(
        refused.rejection,
        Some(Rejection::UndeclaredReuseBoundary),
        "the boundary selection refuses the cheap region"
    );
    assert_eq!(
        refused.stats.fast_path_hits, 0,
        "no fast-path credit for an undeclared boundary"
    );
    assert_eq!(
        refused.stats.reused_tokens, 0,
        "no reuse credit for an undeclared boundary"
    );
    assert_eq!(
        refused.tokens, credited.tokens,
        "the refusal only drops the credit — the stream is the fresh lex"
    );
    assert!(
        credited.stats.fast_path_hits >= 1,
        "the un-gated region edit reuses"
    );
}

/// A declared reuse boundary behaves exactly like the plain region
/// edit — the gate adds nothing when the region sits at a boundary.
#[test]
fn a_declared_boundary_keeps_the_region_edit() {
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
    let gated = engine.incremental_edit_with_region_boundary(
        old,
        &old_tokens,
        ContextHash::region("json"),
        edit,
        &brackets,
        ContextHash::region("json"),
        true,
    );

    assert_eq!(gated, plain, "declared boundary — the gate is transparent");
    assert_eq!(gated.rejection, None);
}

/// The boundary refusal composes with the region-switch refusal: the
/// switch (the stronger, more specific predicate) already refused, and
/// the boundary gate does not overwrite it.
#[test]
fn the_switch_refusal_wins_over_the_boundary_refusal() {
    let engine = engine();
    let old = r#"{"name": "syntact", "n": 42}"#;
    let old_tokens = engine.lexer.lex(old);
    let edit = fixture_edit(old);
    let brackets = brackets();

    let both = engine.incremental_edit_with_region_boundary(
        old,
        &old_tokens,
        ContextHash::region("json"),
        edit,
        &brackets,
        ContextHash::region("toml"),
        false,
    );

    assert_eq!(
        both.rejection,
        Some(Rejection::RegionSwitch),
        "the switch refusal stands"
    );
    assert_eq!(both.stats.fast_path_hits, 0);
}
