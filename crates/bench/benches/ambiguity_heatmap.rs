//! Criterion suites (roadmap §6.2, fourth output artifact): the §6.2
//! ambiguity heatmap over an ambiguous fixture — the corpus profile
//! (table-driver conflict-state decisions per document) joined with the
//! determinism report's static attribution. Run-fast config — budgets
//! are enforced by tests, benches exist to watch trends.

use criterion::{Criterion, criterion_group, criterion_main};
use gir_analysis::{AmbiguityHeatmap, DeterminismReport, profile};
use gir_syntax::load_grammar;
use lr_shadow::{Automaton, Look};

/// Two conflict regions behind an LL(1)-clean dispatch: `region_a`
/// contends on `a` (p/q), `region_b` on `b` (u/v) — the same shape the
/// heatmap tests pin, annotated as island candidates.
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

/// The corpus profile inputs: 64 alternating single- and two-token
/// documents (one `Look` per token).
fn corpus(grammar: &gir_ir::Grammar) -> Vec<Vec<Look>> {
    let a = grammar
        .tokens
        .iter()
        .find(|token| grammar.interner.lookup(token.name) == "a")
        .expect("fixture token")
        .id;
    let b = grammar
        .tokens
        .iter()
        .find(|token| grammar.interner.lookup(token.name) == "b")
        .expect("fixture token")
        .id;
    (0..64)
        .map(|index| {
            if index % 2 == 0 {
                vec![Look::token(a)]
            } else {
                vec![Look::token(a), Look::token(b)]
            }
        })
        .collect()
}

fn heatmap_pipeline(bench: &mut Criterion) {
    let grammar = load_grammar(HEATMAP_GIR).expect("fixture loads");
    let automaton = Automaton::build(&grammar);
    let report = DeterminismReport::compute_with_ambiguities(&grammar, &automaton);
    let feeds = corpus(&grammar);

    bench.bench_function("ambiguity/corpus_profile", |b| {
        b.iter(|| profile(&automaton, &feeds));
    });
    bench.bench_function("ambiguity/heatmap_join", |b| {
        let corpus = profile(&automaton, &feeds);
        b.iter(|| AmbiguityHeatmap::compute(&report, &grammar, &corpus));
    });
}

criterion_group!(benches, heatmap_pipeline);
criterion_main!(benches);
