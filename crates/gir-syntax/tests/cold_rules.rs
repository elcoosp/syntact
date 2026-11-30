//! `cold="true"` on the surface (roadmap §5.4 row 5 TDD: the surface
//! half).
//!
//! Plan line pinned: §5.4's annotations row *"`@cold` on rules |
//! codegen (function placement, `#[cold]`) | error paths auto-cold"*.
//! The IR field shipped with the workspace scaffold (`gir_ir::Rule::
//! cold`, "placed `#[cold]` by codegen") but no `.gir` file could set
//! it. These tests pin the surface half: the key parses into the rule,
//! renders back, lowers into the IR — and the codegen half is pinned
//! by `codegen-rust`'s `cold_rules` and `emitted_crate_compiles`
//! suites.

use gir_ir::TokenId;
use gir_syntax::{SurfaceError, load, load_grammar, render};

/// One annotated rule among un-annotated ones.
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

/// The same grammar without the annotation (all rules warm).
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

/// The annotation reaches the IR rule (rule order: outer, group, inner).
#[test]
fn cold_flag_reaches_the_ir_rule() {
    let grammar = load_grammar(COLD).expect("cold grammar loads");
    assert!(grammar.rules[1].cold, "group is cold");
    assert!(
        !grammar.rules[0].cold && !grammar.rules[2].cold,
        "the rest stay warm"
    );
    // A rule with sync AND cold carries both (the two §5.4 rows compose).
    let text = COLD.replace("cold=\"true\"", "cold=\"true\" sync=\"close\"");
    let both = load_grammar(&text).expect("composed grammar loads");
    assert!(both.rules[1].cold);
    assert_eq!(both.rules[1].sync, vec![TokenId(1)]);
}

/// The un-annotated grammar keeps every rule warm (the default column).
#[test]
fn plain_grammar_stays_warm() {
    let grammar = load_grammar(PLAIN).expect("plain grammar loads");
    assert!(grammar.rules.iter().all(|rule| !rule.cold));
}

/// `cold` renders back onto the rule, so the surface round-trips.
#[test]
fn cold_flag_round_trips_through_render() {
    let doc = load(COLD).expect("doc loads");
    let rendered = render(&doc);
    assert!(rendered.contains("cold=\"true\""), "rendered:\n{rendered}");
    let reloaded = load(&rendered).expect("rendered surface reloads");
    assert_eq!(render(&reloaded), rendered);
    // The warm grammar renders no cold key.
    let warm = render(&load(PLAIN).expect("plain loads"));
    assert!(!warm.contains("cold="), "warm render:\n{warm}");
}

/// A non-boolean value is the loader's shape error.
#[test]
fn cold_non_bool_is_rejected() {
    let text = COLD.replace("cold=\"true\"", "cold=\"maybe\"");
    let err = load(&text).expect_err("non-bool rejected");
    match err {
        SurfaceError::BadValue { expected, .. } => {
            assert!(expected.contains("true"), "expected: {expected}");
        }
        other => panic!("expected BadValue, got {other:?}"),
    }
}
