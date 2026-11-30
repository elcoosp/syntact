//! `insert="tok,…"` end-to-end (roadmap §5.4 row 2 TDD: the codegen
//! half).
//!
//! Plan line pinned: §5.4's annotations row *"`@sync [..]`,
//! `@wrap_error`, `insert=[..]` | recovery synthesis | FOLLOW-based
//! sync + cost table defaults"* — with §5.3's recovery block
//! `value { sync=[…] insert=[true, false, null] }` as the surface
//! shape. The engine half is pinned by the `descent` suite (the first
//! declared candidate materializes as a typed zero-width marker, the
//! un-annotated default keeps the MISSING sentinel); these tests pin
//! the emitted parser to the same contract: every `fn rule_<id>`
//! carries the `insert` local, the declared rule's list is its
//! candidates in declaration order, un-annotated rules emit the empty
//! list, and the emitted `recover` picks the first candidate — so the
//! emitted parser reproduces the engine's run byte-for-byte.

use codegen_rust::emit_crate;
use descent_lower::lower;
use gir_syntax::load_grammar;
use lexgen::compile as lex_compile;

/// `value` is annotated `insert="kw_true,kw_false"` (§5.3's shape).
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

/// The same grammar without the annotation.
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

/// The declared rule's emitted function carries its insertion
/// candidates in declaration order.
#[test]
fn declared_rule_emits_the_candidate_list() {
    let parser = parser_source(DECLARED);
    let grammar = load_grammar(DECLARED).expect("fixture loads");
    let lowered = lower(&grammar).expect("fixture lowers");
    let kw_true = lowered.kind_of_token[2];
    let kw_false = lowered.kind_of_token[3];
    let expected = format!("let insert: &[u16] = &[{kw_true}, {kw_false}];");
    assert!(
        parser.contains(&expected),
        "expected {expected:?} in the emitted parser:\n{parser}"
    );
}

/// Un-annotated rules emit the empty list — the generic missing-marker
/// default survives regeneration (the §5.4 default column).
#[test]
fn plain_rules_emit_the_empty_list() {
    let parser = parser_source(PLAIN);
    assert!(
        parser.contains("let insert: &[u16] = &[];"),
        "every rule fn must carry the insert local:\n{parser}"
    );
}

/// The emitted `recover` picks the first declared candidate and keeps
/// the MISSING sentinel as the default — the engine's contract, line
/// for line.
#[test]
fn emitted_recover_honors_the_declaration() {
    for text in [DECLARED, PLAIN] {
        let parser = parser_source(text);
        assert!(
            parser.contains("fn recover(&mut self, sync: &[u16], insert: &[u16], depth_budget"),
            "recover must take the declared candidates:\n{parser}"
        );
        assert!(
            parser.contains("let kind = insert.first().copied().unwrap_or(MISSING_KIND);"),
            "the declared-candidate selection is missing:\n{parser}"
        );
    }
}
