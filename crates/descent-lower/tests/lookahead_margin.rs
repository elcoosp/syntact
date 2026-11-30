//! The declared margin rides the lowering (roadmap §5.4 row 3 TDD:
//! the descriptor carrier).
//!
//! Plan line pinned: §5.4's annotations table row *"`@reuse`,
//! `@fragile`, `margin`, `context_key` | incremental compiler |
//! statement/block-level reuse, 25-char margin"* — the incremental
//! compiler consumes the margin through the descriptors the same way
//! the fragile flag does: `RuleDesc::margin` carries the declared
//! lookahead extent (§7.7's `recorded_lookahead_margin`) next to
//! `RuleDesc::fragile`, so a host wiring the reuse gate reads both
//! predicates off one descriptor table. `RuleDesc` carries no margin
//! today (grep evidence: the field does not exist), so an annotated
//! grammar's extent dies at the lowering boundary — these tests pin
//! the carrier.

use descent_lower::lower;
use gir_syntax::load_grammar;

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

/// The declared margin lands on the rule's descriptor.
#[test]
fn the_declared_margin_rides_the_descriptor() {
    let grammar = load_grammar(DECLARED).expect("fixture loads");
    let lowered = lower(&grammar).expect("fixture lowers");
    let index = lowered.kind_of_rule[1].expect("expr is a node rule");
    let desc = lowered.desc.rule(index);
    assert_eq!(
        desc.margin,
        Some(25),
        "expr's descriptor carries the declared margin"
    );
    let doc_index = lowered.kind_of_rule[0].expect("doc is a node rule");
    assert_eq!(
        lowered.desc.rule(doc_index).margin,
        None,
        "the un-annotated rule keeps the default"
    );
}

/// The un-annotated grammar's descriptors carry no margin.
#[test]
fn the_plain_grammar_keeps_the_default() {
    let grammar = load_grammar(PLAIN).expect("fixture loads");
    let lowered = lower(&grammar).expect("fixture lowers");
    assert!(
        lowered.desc.rules.iter().all(|desc| desc.margin.is_none()),
        "no declaration — no margin on any descriptor"
    );
}
