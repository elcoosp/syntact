//! The parse-state stamp derivation (TDD): per-token pre-shift states
//! replayed from the shadow automaton's own resolved table.
//!
//! Pins the plan acceptance criterion (issue 045 "Remaining gaps":
//! "`parse_state` reuse — the emitted parser does not yet stamp
//! `parse_state` for incremental reuse (roadmap §7.7)"; roadmap §7.4:
//! *"the parser stamps `state` on emitted `Start` events. This costs
//! one u16 copy per node and buys incremental reuse + recovery
//! planning without any table dispatch on the happy path"*; ADR-005:
//! "`parse_state` … stored per node from day 1"). The derivation walks
//! the same deterministic machine [`lr_shadow::driver::parse`] drives —
//! states come from the shadow table, never from the descent hot path.

use gir_ir::{Grammar, GrammarBuilder, RuleId, TokenId};
use lr_shadow::driver::parse;
use lr_shadow::stamp::shift_states;
use lr_shadow::{Automaton, Look};

/// Token id by name in a fixture grammar (the automaton tests' helper).
fn tok(grammar: &Grammar, name: &str) -> TokenId {
    grammar
        .tokens
        .iter()
        .find(|token| grammar.interner.lookup(token.name) == name)
        .expect("fixture token")
        .id
}

/// A one-rule grammar with tokens `a`/`b` (`kind=lit`), plus a start
/// rule body set by `set`; returns the grammar, `a`, and `b`.
fn tiny_grammar(
    set: fn(&mut GrammarBuilder, TokenId, TokenId, RuleId),
) -> (Grammar, TokenId, TokenId) {
    let mut b = GrammarBuilder::new("tiny");
    let a = b.token_lit("a", "a").expect("t");
    let c = b.token_lit("b", "b").expect("t");
    let s = b.declare_rule("s").expect("r");
    set(&mut b, a, c, s);
    (b.finish().expect("valid"), a, c)
}

/// JSON-shaped fixture (same shape as the automaton tests).
fn json_grammar() -> Grammar {
    let mut b = GrammarBuilder::new("json");
    let lbrace = b.token_lit("lbrace", "{").expect("t");
    let rbrace = b.token_lit("rbrace", "}").expect("t");
    let left_bracket = b.token_lit("lbrack", "[").expect("t");
    let right_bracket = b.token_lit("rbrack", "]").expect("t");
    let colon = b.token_lit("colon", ":").expect("t");
    let comma = b.token_lit("comma", ",").expect("t");
    let string = b.token_re("string", "\"[^\"]*\"").expect("t");
    let number = b.token_re("number", "[0-9]+").expect("t");

    let value = b.declare_rule("value").expect("r");
    let object = b.declare_rule("object").expect("r");
    let array = b.declare_rule("array").expect("r");
    let pair = b.declare_rule("pair").expect("r");
    b.set_body(
        value,
        GrammarBuilder::alt(vec![
            GrammarBuilder::rule_ref(object),
            GrammarBuilder::rule_ref(array),
            GrammarBuilder::token_ref(string),
            GrammarBuilder::token_ref(number),
        ]),
    );
    b.set_body(
        object,
        GrammarBuilder::seq(vec![
            GrammarBuilder::token_ref(lbrace),
            GrammarBuilder::rule_ref(pair),
            GrammarBuilder::rep0(GrammarBuilder::seq(vec![
                GrammarBuilder::token_ref(comma),
                GrammarBuilder::rule_ref(pair),
            ])),
            GrammarBuilder::token_ref(rbrace),
        ]),
    );
    b.set_body(
        array,
        GrammarBuilder::seq(vec![
            GrammarBuilder::token_ref(left_bracket),
            GrammarBuilder::rule_ref(value),
            GrammarBuilder::rep0(GrammarBuilder::seq(vec![
                GrammarBuilder::token_ref(comma),
                GrammarBuilder::rule_ref(value),
            ])),
            GrammarBuilder::token_ref(right_bracket),
        ]),
    );
    b.set_body(
        pair,
        GrammarBuilder::seq(vec![
            GrammarBuilder::token_ref(string),
            GrammarBuilder::token_ref(colon),
            GrammarBuilder::rule_ref(value),
        ]),
    );
    b.finish().expect("valid")
}

#[test]
fn stamps_one_pre_shift_state_per_token() {
    let (grammar, a, _c) = tiny_grammar(|b, a, _c, s| {
        b.set_body(s, GrammarBuilder::token_ref(a));
    });
    let automaton = Automaton::build(&grammar);
    let states = shift_states(&automaton, &[Look::token(a)]).expect("accepts");
    assert_eq!(states.len(), 1, "one stamp per shifted token");
    assert_eq!(
        states[0], automaton.start.0,
        "the first shift leaves the start state (no ε-prefix here)"
    );
}

#[test]
fn stamps_match_the_driver_shift_count() {
    let grammar = json_grammar();
    let automaton = Automaton::build(&grammar);
    // `{ "a": [1, 2] }` — string, braces, brackets, colon, comma, numbers.
    let tokens = [
        Look::token(tok(&grammar, "lbrace")),
        Look::token(tok(&grammar, "string")),
        Look::token(tok(&grammar, "colon")),
        Look::token(tok(&grammar, "lbrack")),
        Look::token(tok(&grammar, "number")),
        Look::token(tok(&grammar, "comma")),
        Look::token(tok(&grammar, "number")),
        Look::token(tok(&grammar, "rbrack")),
        Look::token(tok(&grammar, "rbrace")),
    ];
    let states = shift_states(&automaton, &tokens).expect("accepts");
    assert_eq!(states.len(), tokens.len(), "one stamp per token");
    let outcome = parse(&automaton, &tokens);
    assert!(outcome.accepted);
    assert_eq!(
        states.len(),
        usize::try_from(outcome.shifts).expect("shift count fits usize"),
        "the derivation and the driver agree on the shift count"
    );
}

#[test]
fn nested_regions_carry_distinct_states() {
    let grammar = json_grammar();
    let automaton = Automaton::build(&grammar);
    // `[1]` — the number shifts inside an array.
    let array = [
        Look::token(tok(&grammar, "lbrack")),
        Look::token(tok(&grammar, "number")),
        Look::token(tok(&grammar, "rbrack")),
    ];
    // `{ "a": 1 }` — the same number shifts inside an object pair.
    let object = [
        Look::token(tok(&grammar, "lbrace")),
        Look::token(tok(&grammar, "string")),
        Look::token(tok(&grammar, "colon")),
        Look::token(tok(&grammar, "number")),
        Look::token(tok(&grammar, "rbrace")),
    ];
    let in_array = shift_states(&automaton, &array).expect("accepts");
    let in_object = shift_states(&automaton, &object).expect("accepts");
    assert_ne!(
        in_array[1], in_object[3],
        "ADR-005: the same token under two grammar regions records two \
         states — this is what the reuse predicate consumes"
    );
}

#[test]
fn deterministic_under_repetition() {
    let grammar = json_grammar();
    let automaton = Automaton::build(&grammar);
    let tokens = [Look::token(tok(&grammar, "number"))];
    let first = shift_states(&automaton, &tokens).expect("accepts");
    let second = shift_states(&automaton, &tokens).expect("accepts");
    assert_eq!(first, second, "same (automaton, tokens) → same stamps");
}

#[test]
fn rejection_mirrors_the_driver_step_error() {
    let grammar = json_grammar();
    let automaton = Automaton::build(&grammar);
    // `{ 1` — the object rejects a bare number (a pair needs a string key).
    let tokens = [
        Look::token(tok(&grammar, "lbrace")),
        Look::token(tok(&grammar, "number")),
    ];
    let outcome = parse(&automaton, &tokens);
    assert!(!outcome.accepted);
    let error = outcome.error.expect("rejects");
    let stamped = shift_states(&automaton, &tokens).expect_err("rejects");
    assert_eq!(
        stamped, error,
        "the stamp walk mirrors the driver's rejection"
    );
}
