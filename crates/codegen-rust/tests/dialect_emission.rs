//! `dialect="lts"` end-to-end (roadmap §5.4 row 6 TDD: the codegen
//! half).
//!
//! Plan line pinned: §5.4's annotations row *"`@dialect(name)` gates |
//! all passes | single dialect"* — the passes share one funnel (the
//! descriptor program `descent_lower` builds), and the codegen emitter
//! consumes exactly that program, so the selection's shape is the
//! emitted crate's shape. These tests pin the emission: a `core`
//! selection's emitted `kinds.rs` has no constant for the gated rule
//! (the rule does not exist in the selected program), the `lts`
//! selection's does, and the unselected emission keeps every rule.

use codegen_rust::emit_crate;
use descent_lower::{lower, lower_selected};
use gir_syntax::load_grammar;
use lexgen::compile as lex_compile;

/// The dialect fixture (the `dialect_gates.rs` ternary extension).
const DIALECT_GRAMMAR: &str = r#"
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

/// Emitted `kinds.rs` for a grammar under a lowering (one `pub const`
/// per generated rule kind in declaration order).
fn kinds_source(lowered: &descent_lower::Lowered, scanner: &lexgen::Scanner) -> String {
    let emitted = emit_crate(lowered, scanner, "d", "1.0.0").expect("emits");
    emitted
        .file("src/kinds.rs")
        .expect("kinds module emitted")
        .to_owned()
}

/// The `core` selection's emitted crate has no constant for the gated
/// rule — the rule does not exist in the selected program.
#[test]
fn the_core_selection_omits_the_gated_kind() {
    let grammar = load_grammar(DIALECT_GRAMMAR).expect("fixture loads");
    let selected = lower_selected(&grammar, &["core".to_owned()]).expect("core lowers");
    let scanner = lex_compile(&grammar).expect("fixture lexes");
    let kinds = kinds_source(&selected, &scanner);
    assert_eq!(
        kinds.matches("pub const RULE_").count(),
        2,
        "two active node rules — the gated rule's constant is absent:\n{kinds}"
    );
}

/// The `lts` selection's emitted crate carries every rule's constant.
#[test]
fn the_lts_selection_carries_every_kind() {
    let grammar = load_grammar(DIALECT_GRAMMAR).expect("fixture loads");
    let selected =
        lower_selected(&grammar, &["core".to_owned(), "lts".to_owned()]).expect("lts lowers");
    let scanner = lex_compile(&grammar).expect("fixture lexes");
    let kinds = kinds_source(&selected, &scanner);
    assert_eq!(
        kinds.matches("pub const RULE_").count(),
        3,
        "three active node rules under the admitting selection:\n{kinds}"
    );
}

/// The unselected emission keeps every rule (the §5.4 default column:
/// a single dialect, every rule applies).
#[test]
fn the_unselected_emission_keeps_every_kind() {
    let grammar = load_grammar(DIALECT_GRAMMAR).expect("fixture loads");
    let full = lower(&grammar).expect("unselected lowers");
    let scanner = lex_compile(&grammar).expect("fixture lexes");
    let kinds = kinds_source(&full, &scanner);
    assert_eq!(
        kinds.matches("pub const RULE_").count(),
        3,
        "no selection — every rule emits:\n{kinds}"
    );
}
