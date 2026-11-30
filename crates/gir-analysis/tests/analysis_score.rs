//! The §6.2 determinism-score artifact (TDD).
//!
//! Plan line pinned (§6.2, "Output artifacts (all first-class CLI
//! reports)"): *"determinism score: 98.7% of productions deterministic
//! (LL(1): 91.2%, k>1: 7.5%)"*.
//!
//! The report classifies per rule (`rule <n> backend=… ll1=…` lines)
//! but never aggregated the verdicts: no score, no LL(1) share, no
//! k>1 share — the first artifact §6.2 lists was the one missing. This
//! suite pins the aggregate and its honest mapping onto the
//! codebase's classification: the denominator is the reachable
//! productions; the deterministic set is the descent + pratt backends
//! (one-token dispatch, or dispatch that needs precedence/multi-token
//! machinery — the §6.2 "k>1"/checkpoint-deterministic analogue);
//! table fallback and GLR-island candidates stay OUT of the
//! deterministic set (the score reports determinism, not build
//! viability — `all_deterministic` already answers that question with
//! the island-accepted semantics). The percentages are shares of the
//! productions, so score = LL(1) share + k>1 share.

use gir_analysis::DeterminismReport;
use gir_syntax::load_grammar;

/// Every reachable rule dispatches on one token: 3 productions, all
/// LL(1).
const LL1_GIR: &str = r#"
language "score" version="1.0.0"

tokens {
    a kind=lit "a"
    b kind=lit "b"
}

grammar {
    s kind=alt p q
    p kind=seq a
    q kind=seq b
}
"#;

/// `s` dispatches `p` and `q` on the same token: the dispatch rule
/// needs more than one token of lookahead (table fallback), its
/// branches stay descent.
const FALLBACK_GIR: &str = r#"
language "score" version="1.0.0"

tokens {
    a kind=lit "a"
}

grammar {
    s kind=alt p q
    p kind=seq a
    q kind=seq a
}
"#;

/// A pratt-hinted, left-recursive expression rule: not LL(1)-dispatchable
/// (`expr` reappears as its own leading alternative), but the pratt
/// tables resolve the contention — the k>1 bucket.
const PRATT_GIR: &str = r#"
language "score" version="1.0.0"

tokens {
    id   kind=re "[a-z]+"
    plus kind=lit "+"
}

grammar {
    expr      kind=alt expr-plus primary lbp=2
    expr-plus kind=seq expr plus primary
    primary   kind=seq id
}
"#;

/// A dead rule nothing references: declared but unreachable, so it
/// stays out of the denominator.
const UNREACHABLE_GIR: &str = r#"
language "score" version="1.0.0"

tokens {
    a kind=lit "a"
    b kind=lit "b"
}

grammar {
    s    kind=seq p
    p    kind=seq a
    dead kind=seq b
}
"#;

#[test]
fn an_ll1_grammar_scores_full() {
    let grammar = load_grammar(LL1_GIR).expect("fixture lowers");
    let report = DeterminismReport::compute(&grammar);
    let score = report.score();
    assert_eq!(score.productions, 3);
    assert_eq!(score.deterministic, 3);
    assert_eq!(score.ll1, 3);
    assert_eq!(score.k_gt_1, 0);
    assert_eq!(
        score.to_string(),
        "determinism score: 100.0% of productions deterministic (LL(1): 100.0%, k>1: 0.0%)"
    );
}

#[test]
fn a_table_fallback_drops_the_score() {
    let grammar = load_grammar(FALLBACK_GIR).expect("fixture lowers");
    let report = DeterminismReport::compute(&grammar);
    let score = report.score();
    // `s` falls back to the table; `p`/`q` stay descent.
    assert_eq!(score.productions, 3);
    assert_eq!(score.deterministic, 2);
    assert_eq!(score.ll1, 2);
    assert_eq!(score.k_gt_1, 0);
    assert_eq!(
        score.to_string(),
        "determinism score: 66.7% of productions deterministic (LL(1): 66.7%, k>1: 0.0%)"
    );
}

#[test]
fn a_pratt_rule_lands_in_the_k_gt_1_bucket() {
    let grammar = load_grammar(PRATT_GIR).expect("fixture lowers");
    let report = DeterminismReport::compute(&grammar);
    let score = report.score();
    // `expr` carries the pratt hint and re-occurs leading its own
    // alternative (not LL(1)-dispatchable) — deterministic through the
    // pratt tables, so it is the k>1 share; the two helper rules are
    // plain LL(1) descent.
    assert_eq!(score.productions, 3);
    assert_eq!(score.deterministic, 3);
    assert_eq!(score.ll1, 2);
    assert_eq!(score.k_gt_1, 1);
    assert_eq!(
        score.to_string(),
        "determinism score: 100.0% of productions deterministic (LL(1): 66.7%, k>1: 33.3%)"
    );
}

#[test]
fn unreachable_productions_stay_out_of_the_denominator() {
    let grammar = load_grammar(UNREACHABLE_GIR).expect("fixture lowers");
    let report = DeterminismReport::compute(&grammar);
    let score = report.score();
    // `dead` is declared but unreachable: 2 productions score.
    assert_eq!(score.productions, 2);
    assert_eq!(score.deterministic, 2);
    assert_eq!(score.ll1, 2);
}

#[test]
fn the_score_rides_the_report_display_as_its_last_line() {
    let grammar = load_grammar(LL1_GIR).expect("fixture lowers");
    let report = DeterminismReport::compute(&grammar);
    let rendered = report.to_string();
    let last = rendered.lines().last().expect("non-empty report");
    assert_eq!(
        last,
        "determinism score: 100.0% of productions deterministic (LL(1): 100.0%, k>1: 0.0%)"
    );
}
