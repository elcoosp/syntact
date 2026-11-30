//! `cold="true"` end-to-end (roadmap §5.4 row 5 TDD: the codegen half).
//!
//! Plan line pinned: §5.4's annotations row *"`@cold` on rules |
//! codegen (function placement, `#[cold]`) | error paths auto-cold"* —
//! with §2.1's OXC lesson (*"Every error path annotated `#[cold]`
//! `#[inline(never)]`"*) as the default-inference column. The IR field
//! shipped with the workspace scaffold but nothing consumed it: no
//! surface key, no lowering carrier, no emission. These tests pin the
//! full chain: the annotated rule's emitted `fn rule_<id>` carries
//! `#[cold]`, un-annotated rules do not, and the emitted recovery
//! functions (`recover`/`recover_step`) are cold *without* any
//! annotation — the auto-cold default.

use codegen_rust::emit_crate;
use descent_lower::lower;
use gir_syntax::load_grammar;
use lexgen::compile as lex_compile;

/// `group` is annotated `cold="true"`; `outer` and `inner` are not.
const COLD: &str = r#"
language "s" version="1.0.0" extension="s"

tokens {
    open  kind=lit "("
    close kind=lit ")"
    x     kind=lit "x"
    end   kind=lit "$"
    ws    kind=re "[ \t\r\n]+" trivia="true"
}

grammar {
    outer node="true" kind=seq group end
    group node="true" cold="true" kind=seq open inner close
    inner node="true" kind=alt x group
}
"#;

/// The same grammar without the annotation.
const PLAIN: &str = r#"
language "s" version="1.0.0" extension="s"

tokens {
    open  kind=lit "("
    close kind=lit ")"
    x     kind=lit "x"
    end   kind=lit "$"
    ws    kind=re "[ \t\r\n]+" trivia="true"
}

grammar {
    outer node="true" kind=seq group end
    group node="true" kind=seq open inner close
    inner node="true" kind=alt x group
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

/// The desc-rule index of `group` (node rules are dense in declaration
/// order: outer=0, group=1, inner=2).
fn group_desc_index(text: &str) -> usize {
    let grammar = load_grammar(text).expect("fixture loads");
    let lowered = lower(&grammar).expect("fixture lowers");
    let group_kind = lowered.kind_of_rule[1].expect("group is a node rule");
    lowered
        .desc
        .rules
        .iter()
        .position(|rule| rule.node_kind == group_kind)
        .expect("group has a descriptor")
}

/// The annotated rule's emitted function carries `#[cold]`.
#[test]
fn cold_rule_fn_is_annotated() {
    let parser = parser_source(COLD);
    let index = group_desc_index(COLD);
    let cold_fn = format!("#[cold]\n    fn rule_{index}(");
    assert!(
        parser.contains(&cold_fn),
        "expected {cold_fn:?} in the emitted parser:\n{}",
        cold_fns(&parser)
    );
}

/// Un-annotated rules stay warm (placement is the annotation's point).
#[test]
fn warm_rule_fns_are_not_annotated() {
    let parser = parser_source(COLD);
    let cold_index = group_desc_index(COLD);
    for index in 0..3 {
        if index == cold_index {
            continue;
        }
        let warm_fn = format!("fn rule_{index}(");
        let at = parser
            .find(&warm_fn)
            .unwrap_or_else(|| panic!("rule fn {index} emitted"));
        let prefix = &parser[at.saturating_sub(16)..at];
        assert!(
            !prefix.contains("#[cold]"),
            "rule_{index} must stay warm, prefix: {prefix:?}"
        );
    }
}

/// The un-annotated grammar emits no `#[cold]` on any rule function.
#[test]
fn plain_grammar_emits_no_cold_rules() {
    let parser = parser_source(PLAIN);
    for index in 0..3 {
        let cold_fn = format!("#[cold]\n    fn rule_{index}(");
        assert!(
            !parser.contains(&cold_fn),
            "un-annotated grammar must not place rule_{index} cold"
        );
    }
}

/// The recovery functions are auto-cold in every emission — the §5.4
/// default-inference column ("error paths auto-cold"), no annotation
/// required.
#[test]
fn recovery_fns_are_auto_cold() {
    for text in [COLD, PLAIN] {
        let parser = parser_source(text);
        assert!(
            parser.contains("#[cold]\n    fn recover("),
            "auto-cold recover missing in:\n{}",
            recovery_fns(&parser)
        );
        assert!(
            parser.contains("#[cold]\n    fn recover_step("),
            "auto-cold recover_step missing in:\n{}",
            recovery_fns(&parser)
        );
    }
}

/// The emitted crate with a cold-annotated rule compiles — that is the
/// `emitted_crate_compiles` gate's job, extended with the cold fixture;
/// here we only assert the annotation survives the emission round-trip
/// into the written module source (see `emitted_crate_compiles.rs`).
#[test]
fn emission_is_deterministic_across_the_annotation() {
    let cold = parser_source(COLD);
    let plain = parser_source(PLAIN);
    // The cold emission differs from the plain one in exactly the
    // placement attributes: with the `#[cold]` lines removed (the
    // newline and indent consumed) the sources match again.
    let strip = |source: &str| source.replace("    #[cold]\n    ", "    ");
    assert_eq!(strip(&cold), strip(&plain));
}

/// Every `fn rule_` site with one line of context (test diagnostics).
fn cold_fns(parser: &str) -> String {
    parser
        .lines()
        .enumerate()
        .filter(|(_, line)| line.contains("fn rule_"))
        .map(|(index, line)| format!("{index}: {line}"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The recovery function sites (test diagnostics).
fn recovery_fns(parser: &str) -> String {
    parser
        .lines()
        .enumerate()
        .filter(|(_, line)| line.contains("fn recover"))
        .map(|(index, line)| format!("{index}: {line}"))
        .collect::<Vec<_>>()
        .join("\n")
}
