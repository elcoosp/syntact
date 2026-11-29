//! The region-switch gate on the reuse engine (TDD): §16.C.2's
//! context-hash half — region reuse keyed on the grammar switch.
//!
//! Plan lines pinned (docs/architecture-and-roadmap.md):
//! - §16.C.2 (open question 2): "full multi-language injection
//!   (markdown+code fences) deferred to P3; default: per-region grammar
//!   switch with context hashes" — the switch landed
//!   (`pack_registry::parse_code_regions`); the context-hash half was
//!   tracked and named "remains future work" in the CHANGELOG entry
//!   "The per-region grammar switch": region reuse must be keyed on the
//!   switch, through the incremental engine's `ContextHash` seam;
//! - §7.7 step 4 (the reuse predicate list): "context hash matches
//!   (lezer) when grammar declares `context_key`";
//! - §2.8 (lezer context hashes): "strict mode refuses reuse when
//!   hashes differ".
//!
//! The gate: a region's token stream is produced under the pack the
//! switch selected (its own kind space). Reparsing that stream after an
//! edit is sound only when the switch selected the SAME pack for the
//! fresh walk — a fence whose info string now resolves to a different
//! pack changes the kind space, so the reuse credit is refused
//! ([`Rejection::RegionSwitch`], hit/reuse counters zeroed) while the
//! returned stream stays fresh-lex-identical (the issue 030 equivalence
//! gate): the refusal is the caller's signal to drop the old region
//! tree and parse the region fresh under its new pack.

use std::ops::Range;

use incremental::{ContextHash, Edit, Engine, Lexer, Outcome, Rejection};
use packs_json::kinds as jk;
use packs_json::reference::token_kinds as jt;

/// A real hand lexer over the JSON pack's kind constants (the
/// `parse_state.rs` fixture — lexes any substring deterministically).
struct JsonPackLexer;
impl Lexer for JsonPackLexer {
    fn lex(&self, source: &str) -> Vec<(u16, Range<u32>)> {
        let bytes = source.as_bytes();
        let mut out: Vec<(u16, Range<u32>)> = Vec::new();
        let mut pos = 0_usize;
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

/// The bracket families of the JSON fixture (the `parse_state.rs`
/// fixture's pair table).
fn brackets() -> Vec<(u16, u16)> {
    vec![(jt::LBRACE, jt::RBRACE), (jt::LBRACK, jt::RBRACK)]
}

#[test]
fn equal_region_keys_pass_the_fast_path_through() {
    let engine = engine();
    let old = r#"{"name": "syntact", "n": 42}"#;
    let old_tokens = engine.lexer.lex(old);
    let start = old.find("42").expect("fixture number");
    let edit = Edit::replace(start, start + 2, "43");
    let brackets = brackets();

    let plain = engine.incremental_edit_with_brackets(old, &old_tokens, edit.clone(), &brackets);
    // The region reparsed under the SAME pack (the switch resolved the
    // fence to `json` on both walks): the gate adds nothing.
    let gated = engine.incremental_edit_with_region(
        old,
        &old_tokens,
        ContextHash::region("json"),
        edit,
        &brackets,
        ContextHash::region("json"),
    );

    assert_eq!(
        gated, plain,
        "equal switch keys behave exactly like the plain edit"
    );
    assert_eq!(gated.rejection, None);
    assert_eq!(gated.stats.fast_path_hits, 1, "the fast path still hits");
}

#[test]
fn switched_region_keys_refuse_the_reuse_credit() {
    let engine = engine();
    let old = r#"{"name": "syntact", "n": 42}"#;
    let old_tokens = engine.lexer.lex(old);
    let start = old.find("42").expect("fixture number");
    let edit = Edit::replace(start, start + 2, "43");
    let brackets = brackets();
    let new_source = edit.apply(old);
    let fresh = engine.lexer.lex(&new_source);

    // The fence's info string changed `json` → `toml` in the same edit:
    // the switch now selects a different pack for the region, whose
    // token kinds live in a different kind space. The old stream's
    // credit is refused.
    let Outcome {
        tokens,
        stats,
        rejection,
        changed: _,
    } = engine.incremental_edit_with_region(
        old,
        &old_tokens,
        ContextHash::region("json"),
        edit,
        &brackets,
        ContextHash::region("toml"),
    );

    assert_eq!(
        rejection,
        Some(Rejection::RegionSwitch),
        "the gate refuses reuse across a switch"
    );
    assert_eq!(stats.fast_path_hits, 0, "the hit is withdrawn");
    assert_eq!(
        stats.reused_tokens, 0,
        "no survivor gets reuse credit across a kind-space switch"
    );
    assert_eq!(
        tokens, fresh,
        "the stream itself is untouched — it already equals a fresh lex"
    );
}

#[test]
fn switch_refusal_reports_region_switch_even_after_a_fallback() {
    let engine = engine();
    // Multi-token damage: the plain edit falls back
    // (`MultiTokenDamage`) — the switch refusal is the more specific
    // report (the state gate's discipline).
    let old = r#"{"a": 1, "b": [2, 3]}"#;
    let old_tokens = engine.lexer.lex(old);
    let start = old.find("1, \"b\"").expect("fixture span");
    let edit = Edit::replace(start, start + 6, "10");
    let brackets = brackets();

    let Outcome { rejection, .. } = engine.incremental_edit_with_region(
        old,
        &old_tokens,
        ContextHash::region("json"),
        edit,
        &brackets,
        ContextHash::region("toml"),
    );
    assert_eq!(
        rejection,
        Some(Rejection::RegionSwitch),
        "the specific refusal wins over the fallback's MultiTokenDamage"
    );
}

#[test]
fn switch_refusal_never_changes_the_stream() {
    let engine = engine();
    // The equivalence gate (issue 030) under the refusal path: every
    // gated edit equals a fresh lex of the new source, switch or not.
    let cases: [(&str, &str, usize); 3] = [
        (r#"{"name": "syntact"}"#, "syntact", 0),
        (r#"{"a": 1, "b": [2, 3]}"#, "2, 3", 0),
        (r#"[{"k": 1}, {"k": 2}]"#, "{\"k\": 2}", 0),
    ];
    for (old, needle, _) in cases {
        let old_tokens = engine.lexer.lex(old);
        let start = old.find(needle).expect("fixture span");
        let edit = Edit::replace(start, start + needle.len(), "9");
        let new_source = edit.apply(old);
        let brackets = brackets();
        let gated = engine.incremental_edit_with_region(
            old,
            &old_tokens,
            ContextHash::region("json"),
            edit,
            &brackets,
            ContextHash::region("toml"),
        );
        assert_eq!(
            gated.tokens,
            engine.lexer.lex(&new_source),
            "refused reuse still yields the fresh stream ({old})"
        );
    }
}

#[test]
fn region_keys_key_the_resolved_pack() {
    // The key is the pack the switch RESOLVED (the registry's language
    // hit), not the raw fence info string: two fences whose info
    // strings differ but resolve to the same pack share the key —
    // reuse is keyed on the kind space, nothing else.
    assert_eq!(
        ContextHash::region("json"),
        ContextHash::region("json"),
        "deterministic for the same pack"
    );
    assert_ne!(
        ContextHash::region("json"),
        ContextHash::region("toml"),
        "different packs are different kind spaces"
    );
    assert_ne!(
        ContextHash::region("json"),
        ContextHash(0),
        "no pack name hashes to the zero key (the digest mixes a domain tag)"
    );
}
