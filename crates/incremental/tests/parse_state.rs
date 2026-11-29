//! The §7.7 state gate on the reuse engine (TDD): ADR-005's recorded
//! parse states participate in the reuse predicate list.
//!
//! Plan lines pinned (docs/architecture-and-roadmap.md):
//! - §7.7 step 4: reuse requires the recorded state to match —
//!   tree-sitter's reuse engine "matches against" the per-node
//!   `parse_state` (`parser.c:470-503`, §2.2);
//! - issue 045 "Remaining gaps": "`parse_state` reuse — the emitted
//!   parser does not yet stamp `parse_state` for incremental reuse
//!   (roadmap §7.7)".
//!
//! The gate consumes per-token stamps (the `lr_shadow::stamp`
//! derivation's output): every surviving token's recorded state must
//! equal the fresh walk's state at the same position. A mismatch
//! refuses the reuse credit (`Rejection::StateMismatch`, hit counters
//! zeroed) — the returned stream is unchanged (it already equals a
//! fresh lex; the refusal says the caller's OLD-side annotations are
//! stale, e.g. after a grammar revision re-derived the new stamps).

use std::ops::Range;

use incremental::{Edit, Engine, Lexer, Outcome, Rejection, Stats};
use packs_json::kinds as jk;
use packs_json::reference::token_kinds as jt;

/// A real hand lexer over the JSON pack's kind constants (the
/// `block_fast_path.rs` fixture — lexes any substring deterministically).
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

/// Old states: one per old token, all distinct (proves the gate compares
/// real values, not a constant).
fn fake_states(tokens: &[(u16, Range<u32>)], salt: u32) -> Vec<u32> {
    tokens
        .iter()
        .enumerate()
        .map(|(i, (kind, _))| u32::from(*kind) * 1000 + i as u32 + salt)
        .collect()
}

#[test]
fn matching_states_keep_the_fast_path() {
    let engine = engine();
    let old = r#"{"name": "syntact", "n": 42}"#;
    let old_tokens = engine.lexer.lex(old);
    let old_states = fake_states(&old_tokens, 0);
    let start = old.find("42").expect("fixture number");
    let edit = Edit::replace(start, start + 2, "43");

    let plain = engine.incremental_edit_with_brackets(
        old,
        &old_tokens,
        edit.clone(),
        &[(jt::LBRACE, jt::RBRACE), (jt::LBRACK, jt::RBRACK)],
    );

    // The new stream's states under the SAME walk: identical tokens carry
    // identical states — rebuild the fresh stream's states the same way.
    let new_source = edit.apply(old);
    let fresh = engine.lexer.lex(&new_source);
    let new_states = fake_states(&fresh, 0);
    let gated = engine.incremental_edit_with_states(
        old,
        &old_tokens,
        &old_states,
        edit,
        &[(jt::LBRACE, jt::RBRACE), (jt::LBRACK, jt::RBRACK)],
        &new_states,
    );

    assert_eq!(
        gated.tokens, plain.tokens,
        "states consistent with the fresh walk → the same spliced stream"
    );
    assert_eq!(gated.rejection, plain.rejection, "no new rejection");
    assert_eq!(gated.stats.fast_path_hits, plain.stats.fast_path_hits);
    assert_eq!(gated.stats.reused_tokens, plain.stats.reused_tokens);
    assert_eq!(gated.rejection, None);
    assert_eq!(gated.stats.fast_path_hits, 1);
    assert_eq!(
        gated.stats.state_checked_tokens, 4,
        "every survivor was state-checked (5 old tokens, 1 damaged)"
    );
}

#[test]
fn state_mismatch_refuses_the_reuse_credit() {
    let engine = engine();
    let old = r#"{"name": "syntact", "n": 42}"#;
    let old_tokens = engine.lexer.lex(old);
    let start = old.find("42").expect("fixture number");
    let edit = Edit::replace(start, start + 2, "43");
    let brackets = &[(jt::LBRACE, jt::RBRACE), (jt::LBRACK, jt::RBRACK)];

    let old_states = fake_states(&old_tokens, 0);
    let new_source = edit.apply(old);
    let fresh = engine.lexer.lex(&new_source);
    // Grammar drift: the fresh walk (new grammar revision) derives a
    // state sequence that disagrees at one survivor.
    let mut new_states = fake_states(&fresh, 0);
    let survivor = fresh
        .iter()
        .position(|(kind, _)| *kind == jk::STRING)
        .expect("a string survives");
    new_states[survivor] += 7;

    let Outcome {
        tokens,
        stats,
        rejection,
        changed: _,
    } = engine.incremental_edit_with_states(
        old,
        &old_tokens,
        &old_states,
        edit,
        brackets,
        &new_states,
    );

    assert_eq!(
        rejection,
        Some(Rejection::StateMismatch),
        "the gate refuses reuse when the recorded states disagree"
    );
    assert_eq!(stats.fast_path_hits, 0, "the hit is withdrawn");
    assert_eq!(
        stats.reused_tokens, 0,
        "no survivor gets reuse credit under a state disagreement"
    );
    assert_eq!(
        tokens, fresh,
        "the stream itself is untouched — it already equals a fresh lex"
    );
    assert!(stats.state_checked_tokens >= 1);
}

#[test]
fn unstamped_streams_skip_the_gate() {
    let engine = engine();
    let old = r#"{"name": "syntact", "n": 42}"#;
    let old_tokens = engine.lexer.lex(old);
    let start = old.find("42").expect("fixture number");
    let edit = Edit::replace(start, start + 2, "43");
    let brackets = &[(jt::LBRACE, jt::RBRACE), (jt::LBRACK, jt::RBRACK)];
    let plain = engine.incremental_edit_with_brackets(old, &old_tokens, edit.clone(), brackets);

    // Length-mismatched state tables = an unstamped feed: the gate is a
    // no-op and the outcome is the plain edit's, byte for byte.
    let gated =
        engine.incremental_edit_with_states(old, &old_tokens, &[], edit, brackets, &[1, 2, 3]);
    assert_eq!(
        gated, plain,
        "unstamped streams behave exactly like the plain edit"
    );
    assert_eq!(
        gated.stats,
        Stats {
            state_checked_tokens: 0,
            ..gated.stats
        }
    );
}
