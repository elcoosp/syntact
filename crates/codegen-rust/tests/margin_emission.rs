//! `margin=25` end-to-end (roadmap §5.4 row 3 TDD: the codegen
//! half).
//!
//! Plan line pinned: §5.4's annotations row *"`@reuse`, `@fragile`,
//! `margin`, `context_key` | incremental compiler | statement/block-
//! level reuse, 25-char margin"* — with §7.7's reuse predicate list
//! (*"…`end + recorded_lookahead_margin < fragment.to` (lezer)"*) as
//! the consumer contract. The engine-side gate is pinned by the
//! incremental suite ([`Rejection::LookaheadMargin`]); these tests pin
//! the emission: the emitted parser exports the annotated rule's node
//! kind + declared extent in `RULE_MARGINS`, un-annotated grammars
//! export the empty table, so a host wiring the lezer lookahead-margin
//! predicate can consult the table without re-deriving the annotation
//! (the `FRAGILE_RULE_KINDS` discipline).

use codegen_rust::emit_crate;
use descent_lower::lower;
use gir_syntax::load_grammar;
use lexgen::compile as lex_compile;

/// `expr` is annotated `margin=25`.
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

/// The same grammar without the annotation.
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

/// Emitted parser source for a grammar (the `src/parser.rs` module).
fn parser_source(text: &str) -> String {
    let grammar = load_grammar(text).expect("fixture loads");
    let lowered = lower(&grammar).expect("fixture lowers");
    let scanner = lex_compile(&grammar).expect("fixture lexes");
    let emitted = emit_crate(&lowered, &scanner, "s", "1.0.0").expect("emits");
    emitted
        .file("src/parser.rs")
        .expect("parser module emitted")
        .to_owned()
}

/// The declared margin's kind + extent pair is exported.
#[test]
fn the_declared_pair_is_exported() {
    let parser = parser_source(DECLARED);
    let grammar = load_grammar(DECLARED).expect("fixture loads");
    let lowered = lower(&grammar).expect("fixture lowers");
    let expr_kind = lowered.kind_of_rule[1].expect("expr is a node rule");
    let expected = format!("pub const RULE_MARGINS: &[(u16, u32)] = &[({expr_kind}, 25)];");
    assert!(
        parser.contains(&expected),
        "expected {expected:?} in the emitted parser:\n{parser}"
    );
}

/// The un-annotated grammar exports the empty table.
#[test]
fn the_plain_grammar_exports_the_empty_table() {
    let parser = parser_source(PLAIN);
    assert!(
        parser.contains("pub const RULE_MARGINS: &[(u16, u32)] = &[];"),
        "the empty table must still be exported:\n{parser}"
    );
}
