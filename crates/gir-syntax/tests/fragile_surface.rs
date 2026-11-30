//! The fragile annotation on the surface (roadmap §5.4 row 3 TDD: the
//! `@fragile` surface half).
//!
//! Plan line pinned: §5.4's annotations table row *"`@reuse`,
//! `@fragile`, `margin`, `context_key` | incremental compiler |
//! statement/block-level reuse, 25-char margin"* — the `@reuse` half
//! shipped with the surface (`reuse="true"`, the incremental
//! compiler's worth-reusing boundary) and the IR field shipped with
//! issue 030 (`gir_ir::Rule::fragile`, "speculative-parse boundary"),
//! but the surface could not declare it. These tests pin the declared
//! half: `fragile="true"` on a grammar rule parses, renders back, and
//! lowers into the rule's flag — the §7.7 `!is_fragile` reuse
//! predicate's input.

use gir_syntax::{load, load_grammar, render};

/// A grammar whose `expr` rule is a declared speculative-parse
/// boundary (the classic shape: an expression region the parser may
/// enter speculatively).
const DECLARED: &str = r#"
language "s" version="1.0.0" extension="s"

tokens {
    num kind=re "[0-9]+"
    plus kind=lit "+"
    ws   kind=re "[ \t\r\n]+" trivia="true"
}

grammar {
    doc  node="true" kind=seq expr
    expr node="true" fragile="true" kind=seq num opt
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
    expr node="true" kind=seq num opt
}
"#;

/// The declared flag parses and lands in the IR rule.
#[test]
fn declared_fragile_reaches_the_ir_rule() {
    let grammar = load_grammar(DECLARED).expect("declared grammar loads");
    // Rule declaration order: `doc`(0), `expr`(1).
    assert!(grammar.rules[1].fragile, "expr is a declared boundary");
    assert!(
        !grammar.rules[0].fragile,
        "the un-annotated rule keeps the default"
    );
}

/// The un-annotated grammar keeps the default everywhere.
#[test]
fn plain_grammar_keeps_the_default() {
    let grammar = load_grammar(PLAIN).expect("plain grammar loads");
    assert!(grammar.rules.iter().all(|rule| !rule.fragile));
}

/// `fragile` renders back onto the rule, so the surface round-trips.
#[test]
fn declared_fragile_round_trips_through_render() {
    let doc = load(DECLARED).expect("doc loads");
    let rendered = render(&doc);
    assert!(
        rendered.contains("fragile=\"true\""),
        "rendered:\n{rendered}"
    );
    let reloaded = load(&rendered).expect("rendered surface reloads");
    assert_eq!(render(&reloaded), rendered);
}
