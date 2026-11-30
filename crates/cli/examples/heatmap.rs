//! Example: the §6.2 ambiguity heatmap — per-rule conflict density over
//! corpus profile.
//!
//! The reconciliation verdict was `missing`: of §6.2's four
//! "Output artifacts (all first-class CLI reports)" the heatmap never
//! existed (`grep -rn heatmap` found only the plan doc), while its
//! dependencies were all in place — the determinism report's static
//! conflict attribution and the table driver that parses conflicting
//! grammars. This example drives the new seam
//! (`gir_analysis::heatmap::profile` + `AmbiguityHeatmap`): two corpus
//! documents run through the table machine, every conflict-state
//! decision attributes back to its rule, and the heatmap renders which
//! conflict regions the corpus actually exercises — the unprofiled rows
//! are latent ambiguity, not measured ambiguity.
//!
//! Run: `cargo run -p cli --example heatmap`

use gir_analysis::{AmbiguityHeatmap, DeterminismReport, profile};
use gir_syntax::load_grammar;
use lr_shadow::{Automaton, Look};

/// Two conflict regions behind an LL(1)-clean dispatch: `region_a`
/// contends on `a` (p/q), `region_b` on `b` (u/v). Both are accepted as
/// island candidates (`@allow-ambiguous`) so the grammar builds; the
/// heatmap still reports which regions the corpus drives.
const HEATMAP_GIR: &str = r#"
language "heat" version="1.0.0"

tokens {
    a kind=lit "a"
    b kind=lit "b"
}

grammar {
    document kind=alt region_a region_b
    region_a kind=alt p q allow-ambiguous="true"
    region_b kind=alt u v allow-ambiguous="true"
    p kind=seq a
    q kind=seq a
    u kind=seq b
    v kind=seq b
}
"#;

fn main() {
    let grammar = load_grammar(HEATMAP_GIR).expect("fixture grammar loads");
    let automaton = Automaton::build(&grammar);

    // The corpus: three documents, one of them rejected by the machine
    // (`bb` — region_b's alternatives match a single `b`). Rejections
    // still profile: the decisions up to the stop are real activity.
    let tok = |name: &str| {
        Look::token(
            grammar
                .tokens
                .iter()
                .find(|token| grammar.interner.lookup(token.name) == name)
                .expect("fixture token")
                .id,
        )
    };
    let corpus = vec![vec![tok("a")], vec![tok("b")], vec![tok("b"), tok("b")]];

    let report = DeterminismReport::compute_with_ambiguities(&grammar, &automaton);
    let corpus_profile = profile(&automaton, &corpus);
    let heatmap = AmbiguityHeatmap::compute(&report, &grammar, &corpus_profile);

    println!("== determinism report ==");
    print!("{report}");
    println!("== §6.2 ambiguity heatmap ==");
    print!("{heatmap}");

    // The actionable read: rules with decisions > 0 are conflicts the
    // corpus actually drives; profiled=false rows are latent.
    let exercised: Vec<&str> = heatmap
        .rows
        .iter()
        .filter(|row| row.profiled)
        .map(|row| row.name.as_str())
        .collect();
    println!("corpus-exercised conflict rules: {exercised:?}");
}
