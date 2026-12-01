//! The `reuse` annotation through the lowering (roadmap §5.4 row 3
//! TDD: the carrier half).
//!
//! Plan line pinned (docs/architecture-and-roadmap.md §5.4, annotations
//! row 3): *"`@reuse`, `@fragile`, `margin`, `context_key` | incremental
//! compiler | statement/block-level reuse, 25-char margin"* — the
//! declared reuse boundary must ride [`descent_lower::lower`]'s rule
//! descriptors (`RuleDesc::reuse`) so the emitted crate can export the
//! boundary kinds its hosts consult for §6.1 pass 9's reuse-boundary
//! selection (§7.4's `is_reuse_boundary`: bool — valid entry state for
//! subtree reuse"*). The surface half shipped with issue 030
//! (`reuse="true"` lowers into `gir_ir::Rule::reuse`) — the carrier is
//! the datum the fragile and margin halves already have. The same
//! grammar without the declaration keeps every flag false.

use descent_lower::lower;
use gir_syntax::load_grammar;

/// `object` and `array` declare `reuse="true"` (§5.3's incremental
/// block: "objects/arrays are worth reusing"); `pair` does not.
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

/// The same grammar without the declaration.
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

/// The declared boundaries reach their descriptors; the un-annotated
/// siblings stay false.
#[test]
fn declared_reuse_reaches_the_descriptor() {
    let grammar = load_grammar(DECLARED).expect("declared grammar loads");
    let lowered = lower(&grammar).expect("declared grammar lowers");
    for name in ["object", "array"] {
        let index = descriptor_of(&grammar, &lowered, name);
        assert!(
            lowered.desc.rules[index].reuse,
            "{name}'s descriptor carries the reuse boundary flag"
        );
    }
    // The un-annotated siblings stay false.
    for name in ["doc", "pair"] {
        let index = descriptor_of(&grammar, &lowered, name);
        assert!(
            !lowered.desc.rules[index].reuse,
            "{name} declares no boundary — its descriptor stays false"
        );
    }
}

/// The un-annotated grammar keeps every descriptor flag false.
#[test]
fn plain_grammar_keeps_the_default() {
    let grammar = load_grammar(PLAIN).expect("plain grammar loads");
    let lowered = lower(&grammar).expect("plain grammar lowers");
    assert!(
        lowered.desc.rules.iter().all(|rule| !rule.reuse),
        "no descriptor carries the reuse boundary flag"
    );
}

/// The descriptor index of a named node rule.
fn descriptor_of(grammar: &gir_ir::Grammar, lowered: &descent_lower::Lowered, name: &str) -> usize {
    let id = (0..u32::try_from(grammar.rules.len()).expect("rule count fits u32"))
        .find(|&index| grammar.rule_name(gir_ir::RuleId(index)) == name)
        .unwrap_or_else(|| panic!("{name} is declared"));
    let kind = lowered
        .kind_of_rule
        .get(usize::try_from(id).expect("rule id fits usize"))
        .copied()
        .flatten()
        .unwrap_or_else(|| panic!("{name} is a node rule"));
    lowered
        .desc
        .rules
        .iter()
        .position(|rule| rule.node_kind == kind)
        .unwrap_or_else(|| panic!("{name} has a descriptor"))
}
