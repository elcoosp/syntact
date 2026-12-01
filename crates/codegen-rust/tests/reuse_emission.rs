//! `reuse="true"` end-to-end (roadmap §5.4 row 3 TDD: the codegen
//! half).
//!
//! Plan line pinned (docs/architecture-and-roadmap.md §5.4, annotations
//! row 3): *"`@reuse`, `@fragile`, `margin`, `context_key` | incremental
//! compiler | statement/block-level reuse, 25-char margin"* — with
//! §5.3's incremental block as the semantics (*"reuse = [object,
//! array] // value is cheap; objects/arrays are worth reusing"*), §6.1
//! pass 9's *"Reuse-boundary inference — choose node kinds worth
//! `parse_state`-stamping"*, and §7.4's shadow-state sketch
//! (`is_reuse_boundary`: bool — valid entry state for subtree reuse"*).
//! The surface half shipped with issue 030 (`reuse="true"` parses into
//! `gir_ir::Rule::reuse`) and the render round-trip re-emits it — but
//! no descriptor carried it and no consumer consulted it. These tests
//! pin the emission: the emitted parser exports the declared node
//! kinds in `REUSE_RULE_KINDS`, un-annotated grammars export the empty
//! list, so a host wiring the §7.7 boundary selection can consult the
//! table without re-deriving the annotation (the `FRAGILE_RULE_KINDS`
//! discipline, inverted: the fragile table lists the regions that must
//! not reuse, this one lists the regions worth reusing).

use codegen_rust::emit_crate;
use descent_lower::lower;
use gir_syntax::load_grammar;
use lexgen::compile as lex_compile;

/// `object` and `array` are annotated `reuse="true"` (§5.3's
/// incremental block verbatim: "objects/arrays are worth reusing");
/// `pair` is not.
const DECLARED: &str = r#"
language "s" version="1.0.0" extension="s"

tokens {
    lbrace kind=lit "{"
    rbrace kind=lit "}"
    lbrack kind=lit "["
    rbrack kind=lit "]"
    comma  kind=lit ","
    num    kind=re "[0-9]+"
    ws     kind=re "[ \t\r\n]+" trivia="true"
}

grammar {
    doc    node="true" kind=alt object array pair
    object node="true" reuse="true" kind=seq lbrace num rbrace
    array  node="true" reuse="true" kind=seq lbrack num rbrack
    pair   node="true" kind=seq num comma num
}
"#;

/// The same grammar without the annotations.
const PLAIN: &str = r#"
language "s" version="1.0.0" extension="s"

tokens {
    lbrace kind=lit "{"
    rbrace kind=lit "}"
    lbrack kind=lit "["
    rbrack kind=lit "]"
    comma  kind=lit ","
    num    kind=re "[0-9]+"
    ws     kind=re "[ \t\r\n]+" trivia="true"
}

grammar {
    doc    node="true" kind=alt object array pair
    object node="true" kind=seq lbrace num rbrace
    array  node="true" kind=seq lbrack num rbrack
    pair   node="true" kind=seq num comma num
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

/// The declared reuse boundaries' node kinds are exported, in
/// descriptor order.
#[test]
fn the_declared_kinds_are_exported() {
    let parser = parser_source(DECLARED);
    let grammar = load_grammar(DECLARED).expect("fixture loads");
    let lowered = lower(&grammar).expect("fixture lowers");
    let mut expected_kinds: Vec<u16> = lowered
        .desc
        .rules
        .iter()
        .filter(|rule| rule.reuse)
        .map(|rule| rule.node_kind)
        .collect();
    expected_kinds.sort_unstable();
    let expected = format!("pub const REUSE_RULE_KINDS: &[u16] = &{expected_kinds:?};");
    assert!(
        parser.contains(&expected),
        "expected {expected:?} in the emitted parser:\n{parser}"
    );
}

/// The un-annotated grammar exports the empty list.
#[test]
fn the_plain_grammar_exports_the_empty_list() {
    let parser = parser_source(PLAIN);
    assert!(
        parser.contains("pub const REUSE_RULE_KINDS: &[u16] = &[];"),
        "the empty table must still be exported:\n{parser}"
    );
}

/// The fragile and reuse tables stay independent: declaring a reuse
/// boundary does not flip the fragile table and vice versa.
#[test]
fn the_reuse_table_is_independent_of_the_fragile_table() {
    let parser = parser_source(DECLARED);
    assert!(
        parser.contains("pub const FRAGILE_RULE_KINDS: &[u16] = &[];"),
        "no fragile declaration in this fixture — the fragile table stays empty:\n{parser}"
    );
}
