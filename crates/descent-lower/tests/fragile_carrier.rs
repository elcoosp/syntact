//! The fragile annotation through the lowering (roadmap §5.4 row 3
//! TDD: the carrier half).
//!
//! Plan line pinned: §5.4's annotations row *"`@reuse`, `@fragile`,
//! `margin`, `context_key` | incremental compiler | statement/block-
//! level reuse, 25-char margin"* — the declared boundary must ride
//! [`descent_lower::lower`]'s rule descriptors (`RuleDesc::fragile`)
//! so hosts can consult it for §7.7's `!is_fragile` reuse predicate,
//! and the emitted crate exports the annotated kinds. The same grammar
//! without the declaration keeps every flag false.

use descent_lower::lower;
use gir_syntax::load_grammar;

/// `expr` declares `fragile="true"` — the speculative-parse boundary.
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

/// The declared boundary reaches the descriptor.
#[test]
fn declared_fragile_reaches_the_descriptor() {
    let grammar = load_grammar(DECLARED).expect("declared grammar loads");
    let lowered = lower(&grammar).expect("declared grammar lowers");
    let expr_kind = lowered.kind_of_rule[1].expect("expr is a node rule");
    let index = lowered
        .desc
        .rules
        .iter()
        .position(|rule| rule.node_kind == expr_kind)
        .expect("expr has a descriptor");
    assert!(
        lowered.desc.rules[index].fragile,
        "expr's descriptor carries the boundary flag"
    );
    // The un-annotated sibling stays false.
    let doc_kind = lowered.kind_of_rule[0].expect("doc is a node rule");
    let doc_index = lowered
        .desc
        .rules
        .iter()
        .position(|rule| rule.node_kind == doc_kind)
        .expect("doc has a descriptor");
    assert!(!lowered.desc.rules[doc_index].fragile);
}

/// The un-annotated grammar keeps every descriptor flag false.
#[test]
fn plain_grammar_keeps_the_default() {
    let grammar = load_grammar(PLAIN).expect("plain grammar loads");
    let lowered = lower(&grammar).expect("plain grammar lowers");
    assert!(
        lowered.desc.rules.iter().all(|rule| !rule.fragile),
        "no descriptor carries the boundary flag"
    );
}
