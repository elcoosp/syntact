//! Declared insertion sets on the surface (roadmap §5.4 row 2 TDD: the
//! `insert=[..]` half).
//!
//! Plan line pinned: §5.4's annotations table row *"`@sync [..]`,
//! `@wrap_error`, `insert=[..]` | recovery synthesis | FOLLOW-based
//! sync + cost table defaults"* — together with §5.3's per-rule
//! `recovery { value { sync=[…] insert=[true, false, null] } }` shape:
//! the declared list names the tokens a missing-item site inside the
//! rule may materialize. The IR half shipped with the workspace
//! scaffold (`gir_ir::Rule::insert` + `GrammarBuilder::set_insert`),
//! but no `.gir` file could declare a set: `Rule::insert` was
//! unreachable from the surface. These tests pin the declared half:
//! `insert="tok,…"` on a grammar rule parses, renders back, and lowers
//! into the rule's insertion candidates — while unknown names, trivia
//! tokens, and empty list entries are rejected with the loader's
//! spanned errors, exactly like the declared sync sets.

use gir_ir::TokenId;
use gir_syntax::{SurfaceError, load, load_grammar, render};

/// A grammar whose `value` rule declares `insert="true,false,null"` —
/// §5.3's recovery block shape: the keywords are the tokens a missing
/// `value` may be repaired with (the structured alternatives — object,
/// array — are deliberately absent from the list).
const DECLARED: &str = r#"
language "s" version="1.0.0" extension="s"

tokens {
    lbrace   kind=lit "{"
    rbrace   kind=lit "}"
    colon    kind=lit ":"
    comma    kind=lit ","
    str      kind=re "\"[^\"]*\""
    kw_true  kind=lit "true"
    kw_false kind=lit "false"
    kw_null  kind=lit "null"
    ws       kind=re "[ \t\r\n]+" trivia="true"
}

grammar {
    doc        node="true" kind=seq value
    value      node="true" insert="kw_true,kw_false,kw_null" kind=alt kw_true kw_false kw_null str
    pair       node="true" kind=seq str colon value
}
"#;

/// The same grammar without the declaration (the marker default).
const PLAIN: &str = r#"
language "s" version="1.0.0" extension="s"

tokens {
    lbrace   kind=lit "{"
    rbrace   kind=lit "}"
    colon    kind=lit ":"
    comma    kind=lit ","
    str      kind=re "\"[^\"]*\""
    kw_true  kind=lit "true"
    kw_false kind=lit "false"
    kw_null  kind=lit "null"
    ws       kind=re "[ \t\r\n]+" trivia="true"
}

grammar {
    doc        node="true" kind=seq value
    value      node="true" kind=alt kw_true kw_false kw_null str
    pair       node="true" kind=seq str colon value
}
"#;

/// Token declaration order: `lbrace`(0), `rbrace`(1), `colon`(2),
/// `comma`(3), `str`(4), `kw_true`(5), `kw_false`(6), `kw_null`(7),
/// `ws`(8).
const KW_TRUE: usize = 5;
const KW_FALSE: usize = 6;
const KW_NULL: usize = 7;
const WS: usize = 8;

/// The declared insertion set parses and lands in the IR rule,
/// declaration order preserved (the engine picks the first candidate,
/// so order is semantics).
#[test]
fn declared_insert_reaches_the_ir_rule() {
    let grammar = load_grammar(DECLARED).expect("declared grammar loads");
    // Rule declaration order: `doc`(0), `value`(1), `pair`(2).
    assert_eq!(
        grammar.rules[1].insert,
        vec![
            TokenId(KW_TRUE as u16),
            TokenId(KW_FALSE as u16),
            TokenId(KW_NULL as u16)
        ]
    );
    // The un-annotated rules keep the empty declared set (the generic
    // missing-marker default).
    assert_eq!(grammar.rules[0].insert, Vec::new());
    assert_eq!(grammar.rules[2].insert, Vec::new());
}

/// The un-annotated grammar keeps empty declared sets — the generic
/// missing-marker behavior is untouched (the §5.4 default column).
#[test]
fn plain_grammar_keeps_the_marker_default() {
    let grammar = load_grammar(PLAIN).expect("plain grammar loads");
    assert!(grammar.rules.iter().all(|rule| rule.insert.is_empty()));
    let _ = WS;
}

/// `insert` renders back onto the rule, so the surface round-trips.
#[test]
fn declared_insert_round_trips_through_render() {
    let doc = load(DECLARED).expect("doc loads");
    let rendered = render(&doc);
    assert!(
        rendered.contains("insert=\"kw_true,kw_false,kw_null\""),
        "rendered:\n{rendered}"
    );
    let reloaded = load(&rendered).expect("rendered surface reloads");
    assert_eq!(render(&reloaded), rendered);
}

/// An unknown insert token name is a spanned reference error.
#[test]
fn unknown_insert_token_is_a_reference_error() {
    let text = DECLARED.replace("kw_true,kw_false,kw_null", "kw_true,kw_nope");
    let err = load_grammar(&text).expect_err("unknown name rejected");
    match err {
        SurfaceError::UnknownRef { name, .. } => assert_eq!(name, "kw_nope"),
        other => panic!("expected UnknownRef, got {other:?}"),
    }
}

/// A trivia token in the insertion set is rejected: the clean feed
/// never carries trivia, so a zero-width trivia marker could never
/// render into the source (the same guard the declared sync sets use).
#[test]
fn trivia_insert_token_is_rejected() {
    let text = DECLARED.replace("kw_true,kw_false,kw_null", "kw_true,ws");
    let err = load_grammar(&text).expect_err("trivia token rejected");
    match err {
        SurfaceError::Ir { message, .. } => {
            assert!(message.contains("insert"), "message: {message}");
        }
        other => panic!("expected Ir, got {other:?}"),
    }
}

/// An empty name inside the list is a loader-shape error.
#[test]
fn empty_insert_name_is_rejected() {
    let text = DECLARED.replace("kw_true,kw_false,kw_null", "kw_true,,kw_null");
    let err = load(&text).expect_err("empty name rejected");
    match err {
        SurfaceError::BadValue { expected, .. } => {
            assert!(expected.contains("insert"), "expected: {expected}");
        }
        other => panic!("expected BadValue, got {other:?}"),
    }
}
