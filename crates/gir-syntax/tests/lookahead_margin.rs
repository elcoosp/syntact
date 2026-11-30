//! The `margin` annotation on the surface (roadmap §5.4 row 3 TDD: the
//! `margin` surface half).
//!
//! Plan line pinned: §5.4's annotations table row *"`@reuse`,
//! `@fragile`, `margin`, `context_key` | incremental compiler |
//! statement/block-level reuse, 25-char margin"* — `@reuse` shipped
//! with the surface, `@fragile` with the fragile boundary, the context
//! hash with the region-switch gate; `margin` is the row's remaining
//! datum. §5.3's incremental block spells the default: `margin = 25 //
//! lezer-style lookahead margin`. These tests pin the declared half:
//! `margin=25` on a grammar rule parses, renders back, and lowers
//! into the rule's IR field — the recorded lookahead extent §7.7's
//! reuse predicate (`end + recorded_lookahead_margin < fragment.to`)
//! consumes.

use gir_syntax::{SurfaceError, load, load_grammar, render};

/// A grammar whose `expr` rule declares a 25-byte lookahead margin.
const DECLARED: &str = r#"
language "s" version="1.0.0" extension="s"

tokens {
    num kind=re "[0-9]+"
    plus kind=lit "+"
    ws   kind=re "[ \t\r\n]+" trivia="true"
}

grammar {
    doc  node="true" kind=seq expr
    expr node="true" reuse="true" margin=25 kind=seq num opt
}
"#;

/// The same grammar without the declaration.
const PLAIN: &str = r#"
language "s" version="1.0.0" extension="s"

tokens {
    num kind=re "[0-9]+"
    plus kind=lit "+"
    ws   kind=re "[ \t\r\n]+" trivia="true"
}

grammar {
    doc  node="true" kind=seq expr
    expr node="true" reuse="true" kind=seq num opt
}
"#;

/// The declared margin parses and lands in the IR rule.
#[test]
fn declared_margin_reaches_the_ir_rule() {
    let grammar = load_grammar(DECLARED).expect("declared grammar loads");
    // Rule declaration order: `doc`(0), `expr`(1).
    assert_eq!(
        grammar.rules[1].margin,
        Some(25),
        "expr declares the 25-byte lookahead margin"
    );
    assert_eq!(
        grammar.rules[0].margin, None,
        "the un-annotated rule keeps the default"
    );
}

/// The un-annotated grammar keeps the default everywhere.
#[test]
fn plain_grammar_keeps_the_default() {
    let grammar = load_grammar(PLAIN).expect("plain grammar loads");
    assert!(grammar.rules.iter().all(|rule| rule.margin.is_none()));
}

/// `margin` renders back onto the rule, so the surface round-trips.
#[test]
fn declared_margin_round_trips_through_render() {
    let doc = load(DECLARED).expect("doc loads");
    let rendered = render(&doc);
    assert!(rendered.contains("margin=25"), "rendered:\n{rendered}");
    let reloaded = load(&rendered).expect("rendered surface reloads");
    assert_eq!(render(&reloaded), rendered);
}

/// A non-numeric margin is a shape error, not a silent default.
#[test]
fn non_numeric_margin_is_a_bad_value() {
    let broken = DECLARED.replace("margin=25", "margin=\"wide\"");
    let err = load(&broken).expect_err("non-numeric margin rejected");
    assert!(
        matches!(err, SurfaceError::BadValue { .. }),
        "unexpected error: {err:?}"
    );
}

/// An empty margin value is a shape error too.
#[test]
fn empty_margin_is_a_bad_value() {
    let broken = DECLARED.replace("margin=25", "margin=\"\"");
    let err = load(&broken).expect_err("empty margin rejected");
    assert!(
        matches!(err, SurfaceError::BadValue { .. }),
        "unexpected error: {err:?}"
    );
}
