//! Example: the §6.2 determinism-score artifact — *"Output artifacts
//! (all first-class CLI reports): determinism score: 98.7% of
//! productions deterministic (LL(1): 91.2%, k>1: 7.5%)"*.
//!
//! The determinism report always classified per rule (`rule <n>
//! backend=… ll1=…` lines) but never aggregated the verdicts — the
//! first artifact §6.2 lists was the one missing. [`score`] folds the
//! verdicts into the headline number over the reachable productions:
//! the deterministic set is the descent + pratt backends (one-token
//! dispatch, or dispatch the pratt tables resolve — the §6.2 k>1
//! analogue); table fallback and GLR-island candidates stay out (the
//! score reports determinism, not build viability —
//! `all_deterministic` already answers that with the island-accepted
//! semantics). `syntact check` prints the line for any grammar, and
//! `syntact conflicts` rides it inside the report.
//!
//! This example prints both directions: a clean grammar scoring full,
//! and the conflicting `s → p | q` fixture scoring the drop.
//!
//! Run: `cargo run -p cli --example determinism_score`

use gir_analysis::DeterminismReport;
use gir_syntax::load_grammar;

/// The clean fixture: every reachable rule dispatches on one token.
const CLEAN: &str = r#"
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

/// The conflicting fixture: `s` dispatches `p` and `q` on the same
/// token, so the dispatch rule falls back to the table.
const FALLBACK: &str = r#"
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

fn main() {
    for (name, text) in [("clean", CLEAN), ("table fallback", FALLBACK)] {
        let grammar = load_grammar(text).expect("fixture lowers");
        let report = DeterminismReport::compute(&grammar);
        let score = report.score();
        println!("{name}: {score}");
        println!(
            "  productions={} deterministic={} ll1={} k>1={}",
            score.productions, score.deterministic, score.ll1, score.k_gt_1
        );
    }
}
