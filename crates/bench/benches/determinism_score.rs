//! Criterion suite (roadmap §6.2's determinism-score artifact): the
//! aggregate over the per-rule verdicts beside the ambiguity-marked
//! computation that feeds it.
//!
//! - `compute_json` — `DeterminismReport::compute` over the canonical
//!   JSON grammar (FIRST/FOLLOW fixpoints + LL(1) verdicts + score);
//! - `score_json` — the aggregate itself (`score()`): one pass over the
//!   verdicts (the line `syntact check`/`conflicts` print);
//! - `compute_ambiguous` — `compute_with_ambiguities` over the
//!   conflicting fixture (the automaton-ride the conflicts command
//!   runs, closed by the same score).
//!
//! Run-fast config — budgets are enforced by dhat-counted tests, benches
//! exist to watch trends.

use std::hint::black_box;

use criterion::{Criterion, criterion_group, criterion_main};
use gir_analysis::DeterminismReport;
use gir_syntax::load_grammar;
use lr_shadow::Automaton;

/// The canonical JSON grammar (the README quickstart fixture).
const JSON_GIR: &str = r#"
language "json" version="1.0.0" extension="json"

tokens {
    number  kind=re "[0-9]+" node="true"
    string  kind=re "\"[^\"\\\\]*\"" node="true" index-bound="\""
    lbrace  kind=lit "{"
    rbrace  kind=lit "}"
    lbrack  kind=lit "["
    rbrack  kind=lit "]"
    colon   kind=lit ":"
    comma   kind=lit ","
    ws      kind=re "[ \t\r\n]+" trivia="true"
}

grammar {
    value      kind=alt object array string number
    object     kind=seq lbrace pair-list rbrace node="true" reuse="true"
    pair-list  kind=sep element=pair separator="," allow-trailing="true"
    pair       kind=seq string colon value
    array      kind=seq lbrack value-list rbrack
    value-list kind=sep element=value separator=","
}
"#;

/// The genuinely ambiguous fixture (the `ambiguity` test's grammar):
/// the automaton marks the reduce/reduce contention, `s` falls back to
/// the table, and the score reports the drop.
const AMBIGUOUS_GIR: &str = r#"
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

fn bench_determinism_score(c: &mut Criterion) {
    let json = load_grammar(JSON_GIR).expect("fixture lowers");
    let json_report = DeterminismReport::compute(&json);
    let ambiguous = load_grammar(AMBIGUOUS_GIR).expect("fixture lowers");
    let automaton = Automaton::build(&ambiguous);

    let mut group = c.benchmark_group("determinism_score");
    group.bench_function("compute_json", |b| {
        b.iter(|| DeterminismReport::compute(black_box(&json)));
    });
    group.bench_function("score_json", |b| {
        b.iter(|| black_box(&json_report).score().to_string());
    });
    group.bench_function("compute_ambiguous", |b| {
        b.iter(|| {
            DeterminismReport::compute_with_ambiguities(
                black_box(&ambiguous),
                black_box(&automaton),
            )
        });
    });
    group.finish();
}

criterion_group!(benches, bench_determinism_score);
criterion_main!(benches);
