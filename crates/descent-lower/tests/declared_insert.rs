//! Declared insertion sets through the lowering (roadmap §5.4 row 2
//! TDD: the carrier half).
//!
//! Plan line pinned: §5.4's annotations row *"`@sync [..]`,
//! `@wrap_error`, `insert=[..]` | recovery synthesis | FOLLOW-based
//! sync + cost table defaults"* — the declared candidates must ride
//! [`descent_lower::lower`]'s rule descriptors into the engine and the
//! emitter, remapped into the generated kind space with declaration
//! order preserved (order is priority: the engine materializes the
//! first candidate). The same grammar without the declaration keeps
//! the empty descriptor list — the generic missing-marker default.

use descent_lower::lower;
use gir_syntax::load_grammar;

/// `value` declares `insert="kw_true,kw_false"` (§5.3's
/// `insert=[true, false, null]` shape).
const DECLARED: &str = r#"
language "s" version="1.0.0" extension="s"

tokens {
    lparen   kind=lit "("
    rparen   kind=lit ")"
    kw_true  kind=lit "true"
    kw_false kind=lit "false"
    ws       kind=re "[ \t\r\n]+" trivia="true"
}

grammar {
    outer node="true" kind=seq lparen value rparen
    value node="true" insert="kw_true,kw_false" kind=seq kw_true kw_false
}
"#;

/// The same grammar without the declaration.
const PLAIN: &str = r#"
language "s" version="1.0.0" extension="s"

tokens {
    lparen   kind=lit "("
    rparen   kind=lit ")"
    kw_true  kind=lit "true"
    kw_false kind=lit "false"
    ws       kind=re "[ \t\r\n]+" trivia="true"
}

grammar {
    outer node="true" kind=seq lparen value rparen
    value node="true" kind=seq kw_true kw_false
}
"#;

/// The declared set reaches the descriptor in declaration order,
/// remapped into the generated kind space.
#[test]
fn declared_insert_reaches_the_descriptor() {
    let grammar = load_grammar(DECLARED).expect("declared grammar loads");
    let lowered = lower(&grammar).expect("declared grammar lowers");
    let kw_true = lowered.kind_of_token[2];
    let kw_false = lowered.kind_of_token[3];
    let insert = &lowered.desc.rules[value_desc_index(&lowered)].insert;
    assert_eq!(insert, &vec![kw_true, kw_false], "declaration order kept");
}

/// The un-annotated grammar keeps empty descriptor lists — the generic
/// missing-marker default (the §5.4 default column).
#[test]
fn plain_grammar_keeps_the_marker_default() {
    let grammar = load_grammar(PLAIN).expect("plain grammar loads");
    let lowered = lower(&grammar).expect("plain grammar lowers");
    assert!(
        lowered.desc.rules.iter().all(|rule| rule.insert.is_empty()),
        "no descriptor carries a declared set"
    );
}

/// Index into `lowered.desc.rules` of the `value` rule (IR rule #1).
fn value_desc_index(lowered: &descent_lower::Lowered) -> usize {
    let value_kind = lowered.kind_of_rule[1].expect("value is a node rule");
    lowered
        .desc
        .rules
        .iter()
        .position(|rule| rule.node_kind == value_kind)
        .expect("value has a descriptor")
}
