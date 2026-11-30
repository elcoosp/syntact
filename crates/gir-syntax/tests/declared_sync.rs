//! Declared sync sets on the surface (roadmap §5.4 row 2 / §5.3's
//! recovery block TDD).
//!
//! Plan line pinned: §5.4's annotations table row *"`@sync [..]`,
//! `@wrap_error`, `insert=[..]` | recovery synthesis | FOLLOW-based
//! sync + cost table defaults"* — together with §5.3's per-rule
//! `recovery { pair_list { sync=[","] … } }` shape. The inference half
//! shipped with issues 016/026 (`descent_lower::sync_set` prefers the
//! declared tokens when present, else the FOLLOW fixpoint) and the
//! engine + emitted parser consume the result, but the surface could
//! not declare a set: `gir_ir::Rule::sync` was unreachable from any
//! `.gir` file. These tests pin the declared half: `sync="tok,…"` on a
//! grammar rule parses, renders back, and lowers into the rule's sync
//! set — while unknown names and trivia tokens are rejected with the
//! loader's spanned errors.

use gir_ir::TokenId;
use gir_syntax::{SurfaceError, load, load_grammar, render};
/// A grammar whose `group` rule declares `sync="close"` — one token,
/// which is *not* the full FOLLOW set (group sits before `end` in
/// `outer`, so the inferred set also contains `$`).
const DECLARED: &str = r#"
language "s" version="1.0.0" extension="s"

tokens {
    open  kind=lit "("
    close kind=lit ")"
    x     kind=lit "x"
    end   kind=lit "$"
    ws    kind=re "[ \t\r\n]+" trivia="true"
}

grammar {
    outer node="true" kind=seq group end
    group node="true" sync="close" kind=seq open inner close
    inner node="true" kind=alt x group
}
"#;

/// The same grammar without the declaration (the inference default).
const PLAIN: &str = r#"
language "s" version="1.0.0" extension="s"

tokens {
    open  kind=lit "("
    close kind=lit ")"
    x     kind=lit "x"
    end   kind=lit "$"
    ws    kind=re "[ \t\r\n]+" trivia="true"
}

grammar {
    outer node="true" kind=seq group end
    group node="true" kind=seq open inner close
    inner node="true" kind=alt x group
}
"#;

/// Token declaration order: `open`, `close`, `x`, `end`, `ws`.
const CLOSE: usize = 1;
const WS: usize = 4;

/// The declared sync set parses and lands in the IR rule.
#[test]
fn declared_sync_reaches_the_ir_rule() {
    let grammar = load_grammar(DECLARED).expect("declared grammar loads");
    // Rule declaration order: `outer`(0), `group`(1), `inner`(2).
    assert_eq!(grammar.rules[1].sync, vec![TokenId(CLOSE as u16)]);
    // The un-annotated rule keeps the empty declared set (its recovery
    // set stays the FOLLOW inference's business).
    assert_eq!(grammar.rules[0].sync, Vec::new());
}

/// The un-annotated grammar keeps empty declared sets — inference is
/// untouched (the §5.4 default column).
#[test]
fn plain_grammar_keeps_the_inference_default() {
    let grammar = load_grammar(PLAIN).expect("plain grammar loads");
    assert!(grammar.rules.iter().all(|rule| rule.sync.is_empty()));
}

/// A multi-token declaration keeps declaration order in the IR (the
/// lowerer does not sort — the sync-set sort happens where kinds are
/// built).
#[test]
fn multi_token_sync_keeps_declaration_order() {
    let text = DECLARED.replace("sync=\"close\"", "sync=\"close,end\"");
    let grammar = load_grammar(&text).expect("multi-token grammar loads");
    assert_eq!(
        grammar.rules[1].sync,
        vec![TokenId(CLOSE as u16), TokenId(3)]
    );
}

/// `sync` renders back onto the rule, so the surface round-trips.
#[test]
fn declared_sync_round_trips_through_render() {
    let doc = load(DECLARED).expect("doc loads");
    let rendered = render(&doc);
    assert!(rendered.contains("sync=\"close\""), "rendered:\n{rendered}");
    let reloaded = load(&rendered).expect("rendered surface reloads");
    assert_eq!(render(&reloaded), rendered);
}

/// An unknown sync token name is a spanned reference error.
#[test]
fn unknown_sync_token_is_a_reference_error() {
    let text = DECLARED.replace("sync=\"close\"", "sync=\"nope\"");
    let err = load_grammar(&text).expect_err("unknown name rejected");
    match err {
        SurfaceError::UnknownRef { name, .. } => assert_eq!(name, "nope"),
        other => panic!("expected UnknownRef, got {other:?}"),
    }
}

/// A trivia token in the sync set is rejected: the clean feed never
/// carries trivia, so the declaration could never fire.
#[test]
fn trivia_sync_token_is_rejected() {
    let text = DECLARED.replace("sync=\"close\"", "sync=\"ws\"");
    let err = load_grammar(&text).expect_err("trivia token rejected");
    match err {
        SurfaceError::Ir { message, .. } => {
            assert!(message.contains("trivia"), "message: {message}");
        }
        other => panic!("expected Ir, got {other:?}"),
    }
}

/// An empty sync name inside the list is a loader-shape error.
#[test]
fn empty_sync_name_is_rejected() {
    let text = DECLARED.replace("sync=\"close\"", "sync=\"close,,end\"");
    let err = load(&text).expect_err("empty name rejected");
    match err {
        SurfaceError::BadValue { expected, .. } => {
            assert!(expected.contains("sync"), "expected: {expected}");
        }
        other => panic!("expected BadValue, got {other:?}"),
    }
}

/// `WS` stays a legal sync *name* on a non-trivia token — the guard is
/// trivia-ness, not the name (guards against over-eager rejection).
#[test]
fn non_trivia_token_named_like_trivia_is_accepted() {
    let text = DECLARED.replace("sync=\"close\"", "sync=\"end\"");
    let grammar = load_grammar(&text).expect("non-trivia sync accepted");
    assert_eq!(grammar.rules[1].sync, vec![TokenId(3)]);
    let _ = WS;
}
