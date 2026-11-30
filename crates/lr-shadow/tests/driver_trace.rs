//! The table driver's conflict-state visit trace (roadmap §6.2's corpus
//! profile seam).
//!
//! Plan line pinned (§6.2): *"ambiguity heatmap:  per-rule conflict
//! density over corpus profile"* — the profile half needs the machine's
//! per-state decision counts: [`driver::parse_traced`] runs the same
//! deterministic machine as [`driver::parse`] and additionally records
//! how many decisions fired per visited state, so a corpus's
//! conflict-region activity becomes measurable. The plain
//! [`driver::parse`] stays the trace-free path; both must agree on every
//! outcome (ADR-013's no-drift posture for sibling entry points).

use gir_syntax::load_grammar;
use lr_shadow::Automaton;
use lr_shadow::driver::{StateVisits, parse, parse_traced};
use lr_shadow::lower::Look;

/// Two alternatives reduce on the same lookahead: the reduce/reduce
/// contention between `p -> a` and `q -> a` on the pseudo-EOF.
const RR_GIR: &str = r#"
language "amb" version="1.0.0"

tokens {
    a kind=lit "a"
}

grammar {
    s kind=alt p q
    p kind=seq a
    q kind=seq a
}
"#;

/// A conflict-free grammar: every state visit is a non-conflict decision.
const CLEAN_GIR: &str = r#"
language "clean" version="1.0.0"

tokens {
    a kind=lit "a"
    b kind=lit "b"
}

grammar {
    document kind=seq a b
}
"#;

/// Token id by name in a fixture grammar.
fn tok(grammar: &gir_ir::Grammar, name: &str) -> gir_ir::TokenId {
    grammar
        .tokens
        .iter()
        .find(|token| grammar.interner.lookup(token.name) == name)
        .expect("fixture token")
        .id
}

/// The scanner-equivalent feed: one `Look` per named token.
fn feed(grammar: &gir_ir::Grammar, names: &[&str]) -> Vec<Look> {
    names
        .iter()
        .map(|name| Look::token(tok(grammar, name)))
        .collect()
}

#[test]
fn the_traced_machine_agrees_with_the_plain_machine_everywhere() {
    let grammar = load_grammar(RR_GIR).expect("fixture loads");
    let automaton = Automaton::build(&grammar);
    let feeds = [
        feed(&grammar, &["a"]),
        feed(&grammar, &[]),
        feed(&grammar, &["a", "a"]),
    ];
    for tokens in &feeds {
        assert_eq!(
            parse(&automaton, tokens),
            parse_traced(&automaton, tokens, &mut StateVisits::new()),
            "the traced machine is the plain machine plus the recorder"
        );
    }
}

#[test]
fn the_trace_records_a_decision_per_conflict_state_visit() {
    let grammar = load_grammar(RR_GIR).expect("fixture loads");
    let automaton = Automaton::build(&grammar);
    let conflict_state = lr_shadow::ambiguity_marks(&automaton)[0].states[0];

    let mut visits = StateVisits::new();
    parse_traced(&automaton, &feed(&grammar, &["a"]), &mut visits);
    assert_eq!(
        visits.get(conflict_state.0),
        1,
        "one document, one decision at the contention state"
    );

    // The recorder accumulates: a second run over the same feed adds one
    // more decision at the same state.
    parse_traced(&automaton, &feed(&grammar, &["a"]), &mut visits);
    assert_eq!(visits.get(conflict_state.0), 2, "records accumulate");
}

#[test]
fn a_clean_grammars_decisions_attribute_to_nothing() {
    let grammar = load_grammar(CLEAN_GIR).expect("fixture loads");
    let automaton = Automaton::build(&grammar);
    assert!(
        lr_shadow::ambiguity_marks(&automaton).is_empty(),
        "the fixture has no contention"
    );

    let mut visits = StateVisits::new();
    let outcome = parse_traced(&automaton, &feed(&grammar, &["a", "b"]), &mut visits);
    assert!(outcome.accepted, "the clean feed accepts");

    // The trace counts every decision the machine makes: one per
    // iteration — shifts, reduces, and the final accept.
    let total: u64 = visits.iter().map(|(_state, count)| count).sum();
    assert_eq!(
        total,
        outcome.shifts + outcome.reduces + u64::from(outcome.accepted),
        "every machine step is a recorded decision"
    );
    // None of them lands at a conflict state: the join (gir-analysis'
    // heatmap) attributes nothing on a clean grammar.
    let conflict_states: std::collections::BTreeSet<u32> = lr_shadow::ambiguity_marks(&automaton)
        .iter()
        .flat_map(|mark| mark.states.iter().map(|state| state.0))
        .collect();
    assert!(
        visits
            .iter()
            .all(|(state, _count)| !conflict_states.contains(&state)),
        "a clean grammar visits no conflict states"
    );
}

#[test]
fn the_disabled_recorder_records_nothing() {
    let grammar = load_grammar(RR_GIR).expect("fixture loads");
    let automaton = Automaton::build(&grammar);

    let mut visits = StateVisits::disabled();
    let outcome = parse_traced(&automaton, &feed(&grammar, &["a"]), &mut visits);
    assert!(outcome.accepted, "the machine runs unchanged");
    assert_eq!(
        visits.iter().count(),
        0,
        "the disabled recorder stores none"
    );
}
