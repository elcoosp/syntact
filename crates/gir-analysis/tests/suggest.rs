//! The §6.2/§9.2 conflict-fix suggestion gate: the report's suggested
//! fix blocks.
//!
//! Plan lines pinned — §6.2's conflict-report artifact: *"conflict
//! report:    1 shift/reduce in `old_ternary`, suggested fix:
//! @pratt(right, 4)"* — and §9.2's good-diagnostics block: *"suggestion:
//! right-associativity is standard here — @pratt { assoc = right }
//! (most languages) or wrap the consequent …"*. The report already
//! rendered the two contending derivations; the suggested fix was the
//! missing half of the artifact (the reconciliation verdict was
//! `partial`). The classifier is deterministic over the ambiguity mark:
//! an accepted island needs no fix; a shift/reduce contention gets the
//! §9.2 precedence block (with the wrap alternative); a reduce/reduce
//! contention gets the factoring/island path (ADR-007's accepted
//! ambiguity route).

use gir_analysis::DeterminismReport;
use gir_analysis::suggest::{Suggestion, classify};
use gir_syntax::load_grammar;
use lr_shadow::Automaton;

/// The §9.2 shape: a shift/reduce contention on the `else` lookahead
/// (dangling else — the operator/continuation ambiguity class the plan's
/// ternary example stands for).
const SHIFT_REDUCE_GIR: &str = r#"
language "sr" version="1.0.0"

tokens {
    i kind=lit "if"
    t kind=lit "then"
    e kind=lit "else"
    x kind=lit "c"
}

grammar {
    s kind=seq stmt
    stmt kind=alt full bare other
    full kind=seq i x t stmt e stmt
    bare kind=seq i x t stmt
    other kind=seq x
}
"#;

/// A reduce/reduce contention: `p -> a` and `q -> a` reduce on the same
/// lookahead, nothing accepted as an island.
const REDUCE_REDUCE_GIR: &str = r#"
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

/// The same contention with the annotation: an accepted island
/// candidate — no fix required.
const ISLAND_GIR: &str = r#"
language "amb" version="1.0.0"

tokens {
    a kind=lit "a"
}

grammar {
    s kind=alt p q allow-ambiguous="true"
    p kind=seq a
    q kind=seq a
}
"#;

fn report_for(text: &str) -> DeterminismReport {
    let grammar = load_grammar(text).expect("fixture grammar loads");
    let automaton = Automaton::build(&grammar);
    DeterminismReport::compute_with_ambiguities(&grammar, &automaton)
}

#[test]
fn the_shift_reduce_report_suggests_the_pratt_fix() {
    let report = report_for(SHIFT_REDUCE_GIR);
    assert!(!report.ambiguities.is_empty(), "the fixture has a mark");
    let rendered = format!("{report}");

    assert!(
        rendered.contains("suggestion:"),
        "the fix block renders:\n{rendered}"
    );
    assert!(
        rendered.contains("right-associativity is standard here"),
        "the §9.2 wording renders:\n{rendered}"
    );
    assert!(
        rendered.contains("@pratt { assoc = right }"),
        "the plan's fix renders (@pratt(right, 4) in §6.2's shorthand):\n{rendered}"
    );
    assert!(
        rendered.contains("or wrap the contending region in a grouping rule"),
        "the §9.2 alternative renders:\n{rendered}"
    );
}

#[test]
fn the_reduce_reduce_report_suggests_factoring_or_an_island() {
    let report = report_for(REDUCE_REDUCE_GIR);
    assert!(!report.ambiguities.is_empty(), "the fixture has a mark");
    let rendered = format!("{report}");

    assert!(
        rendered.contains("factor the contending productions' shared prefix"),
        "the factoring path renders:\n{rendered}"
    );
    assert!(
        rendered.contains("allow-ambiguous=\"true\""),
        "the ADR-007 island route renders:\n{rendered}"
    );
}

#[test]
fn the_island_candidate_reports_no_fix_required() {
    let report = report_for(ISLAND_GIR);
    assert!(
        report.ambiguities.iter().all(|ambiguity| ambiguity.allowed),
        "the fixture's region is accepted"
    );
    let rendered = format!("{report}");
    assert!(
        rendered.contains("island candidate accepted — no fix required"),
        "the accepted-region wording renders:\n{rendered}"
    );
    assert!(
        !rendered.contains("@pratt"),
        "no precedence fix rides an accepted region:\n{rendered}"
    );
}

#[test]
fn the_classifier_is_deterministic_over_the_mark() {
    let shift_reduce = &report_for(SHIFT_REDUCE_GIR).ambiguities[0];
    let reduce_reduce = &report_for(REDUCE_REDUCE_GIR).ambiguities[0];
    let island = &report_for(ISLAND_GIR).ambiguities[0];

    assert_eq!(classify(shift_reduce), Suggestion::PrattRight);
    assert_eq!(classify(reduce_reduce), Suggestion::Factor);
    assert_eq!(classify(island), Suggestion::Island);
    // Classifying twice is the same verdict (a pure function of the mark).
    assert_eq!(classify(shift_reduce), classify(shift_reduce));

    // The block form renders byte-stably.
    let first = format!("{shift_reduce}");
    let second = format!("{shift_reduce}");
    assert_eq!(first, second, "ADR-013: identical marks render identically");
}

#[test]
fn every_reported_ambiguity_carries_its_suggestion() {
    for (text, expected) in [
        (SHIFT_REDUCE_GIR, Suggestion::PrattRight),
        (REDUCE_REDUCE_GIR, Suggestion::Factor),
        (ISLAND_GIR, Suggestion::Island),
    ] {
        let report = report_for(text);
        assert!(!report.ambiguities.is_empty(), "fixture carries a mark");
        let rendered = format!("{report}");
        let blocks = rendered.matches("suggestion:").count();
        assert_eq!(
            blocks,
            report.ambiguities.len(),
            "one suggestion block per ambiguity:\n{rendered}"
        );
        for ambiguity in &report.ambiguities {
            assert_eq!(
                classify(ambiguity),
                expected,
                "the fixture classifies as pinned"
            );
        }
    }
}
