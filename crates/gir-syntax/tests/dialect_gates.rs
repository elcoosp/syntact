//! The dialect gates on the surface (roadmap §5.4 row 6 TDD: the
//! `@dialect` surface half).
//!
//! Plan line pinned: §5.4's annotations table row *"`@dialect(name)`
//! gates | all passes | single dialect"* — with §5.2's package-layout
//! manifest (*"manifest.kdl … metadata, capabilities, opt-level,
//! dialects"*) as the declaration half: the `language` node's
//! `dialects=…` key is this codebase's manifest line, and the rule key
//! `dialect="lts"` is the gate. The default-inference column is the
//! single dialect: no declaration, every rule applies. These tests pin
//! the declared half: both keys parse, render back, and lower into the
//! IR's dialect fields — and a gate referencing an undeclared dialect
//! is a reference error with the rule's span.

use gir_syntax::{SurfaceError, load, load_grammar, render};

/// A grammar with two declared dialects and one gated rule.
const DECLARED: &str = r#"
language "d" version="1.0.0" extension="d" dialects="core,lts"

tokens {
    id     kind=re "[a-z]+" node="true"
    lparen kind=lit "("
    rparen kind=lit ")"
    q      kind=lit "?"
    colon  kind=lit ":"
    ws     kind=re "[ \t\r\n]+" trivia="true"
}

grammar {
    expr    node="true" kind=alt ternary primary
    ternary node="true" dialect="lts" kind=seq lparen expr q expr colon expr rparen
    primary node="true" kind=seq id
}
"#;

/// The same grammar without any dialect machinery.
const PLAIN: &str = r#"
language "d" version="1.0.0" extension="d"

tokens {
    id     kind=re "[a-z]+" node="true"
    lparen kind=lit "("
    rparen kind=lit ")"
    q      kind=lit "?"
    colon  kind=lit ":"
    ws     kind=re "[ \t\r\n]+" trivia="true"
}

grammar {
    expr    node="true" kind=alt ternary primary
    ternary node="true" kind=seq lparen expr q expr colon expr rparen
    primary node="true" kind=seq id
}
"#;

/// The declared dialect set parses and lands in the IR grammar.
#[test]
fn declared_dialects_reach_the_ir_grammar() {
    let grammar = load_grammar(DECLARED).expect("declared grammar loads");
    assert_eq!(
        grammar.dialects,
        vec!["core".to_owned(), "lts".to_owned()],
        "the manifest line declares the dialect set in order"
    );
}

/// The declared gate parses and lands in the IR rule; ungated rules
/// keep the default.
#[test]
fn declared_gate_reaches_the_ir_rule() {
    let grammar = load_grammar(DECLARED).expect("declared grammar loads");
    // Rule declaration order: `expr`(0), `ternary`(1), `primary`(2).
    assert_eq!(
        grammar.rules[1].dialect.as_deref(),
        Some("lts"),
        "ternary gates on the lts dialect"
    );
    assert!(
        grammar.rules[0].dialect.is_none() && grammar.rules[2].dialect.is_none(),
        "the ungated rules keep the single-dialect default"
    );
}

/// The un-annotated grammar keeps the defaults everywhere.
#[test]
fn plain_grammar_keeps_the_defaults() {
    let grammar = load_grammar(PLAIN).expect("plain grammar loads");
    assert_eq!(grammar.dialects, [] as [String; 0]);
    assert!(grammar.rules.iter().all(|rule| rule.dialect.is_none()));
}

/// Both keys render back, so the surface round-trips.
#[test]
fn declared_dialects_round_trip_through_render() {
    let doc = load(DECLARED).expect("doc loads");
    let rendered = render(&doc);
    assert!(
        rendered.contains("dialects=\"core,lts\"") && rendered.contains("dialect=\"lts\""),
        "rendered:\n{rendered}"
    );
    let reloaded = load(&rendered).expect("rendered surface reloads");
    assert_eq!(render(&reloaded), rendered);
}

/// A gate referencing an undeclared dialect is a reference error at the
/// rule's span — the gate is a reference, and the declared set is what
/// it references.
#[test]
fn undeclared_gate_is_a_reference_error() {
    let broken = DECLARED.replace("dialect=\"lts\"", "dialect=\"future\"");
    let err = load_grammar(&broken).expect_err("undeclared gate rejected");
    assert!(
        matches!(err, SurfaceError::Ir { .. }),
        "unexpected error: {err:?}"
    );
}

/// An empty dialect list entry is a shape error (no silent names).
#[test]
fn empty_dialect_list_entry_is_a_bad_value() {
    let broken = DECLARED.replace("dialects=\"core,lts\"", "dialects=\"core,\"");
    let err = load(&broken).expect_err("empty dialect name rejected");
    assert!(
        matches!(err, SurfaceError::BadValue { .. }),
        "unexpected error: {err:?}"
    );
}
