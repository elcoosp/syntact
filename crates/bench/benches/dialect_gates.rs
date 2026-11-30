//! Criterion suite (roadmap §5.4 row 6's `@dialect` gates): the
//! selection seam's costs beside the unselected lowering.
//!
//! - `lower_unselected` — `lower()`: every dialect active (the §5.4
//!   default column; the pre-gates behavior, unchanged);
//! - `lower_core_selection` — `lower_selected(&["core"])`: the gated
//!   rule projects out;
//! - `parse_core_selection` — the selected program parsing (the
//!   descriptor table the run executes is the selected one).
//!
//! The outputs are equivalence-gated
//! (`crates/descent-lower/tests/dialect_gates.rs`); this bench watches
//! trends. Run-fast config — budgets are enforced by dhat-counted
//! tests, benches exist to watch trends.

use std::hint::black_box;

use criterion::{Criterion, criterion_group, criterion_main};
use descent_lower::lower_selected;
use gir_syntax::load_grammar;

/// The dialect fixture (the ternary extension).
const DIALECT_GRAMMAR: &str = r#"
language "d" version="1.0.0" extension="d" dialects="core,lts"

tokens {
    id     kind=re "[a-z]+" node="true"
    lparen kind=lit "("
    rparen kind=lit ")"
    q      kind=lit "?"
    colon  kind=lit ":"
    ws     kind=re "[ \t\r\n]+" trivia="true"
}

grammar {
    expr    node="true" kind=alt ternary primary
    ternary node="true" dialect="lts" kind=seq lparen expr q expr colon expr rparen
    primary node="true" kind=seq id
}
"#;

fn bench_dialect_gates(c: &mut Criterion) {
    let grammar = load_grammar(DIALECT_GRAMMAR).expect("fixture loads");
    let core = lower_selected(&grammar, &["core".to_owned()]).expect("core lowers");
    let scanner = lexgen::compile(&grammar).expect("fixture lexes");
    let source = "( alpha ? beta : alpha )";
    let feed = core.feed(&scanner, source);

    let mut group = c.benchmark_group("dialect_gates");

    group.bench_function("lower_unselected", |b| {
        b.iter(|| {
            let lowered = descent_lower::lower(black_box(&grammar));
            lowered.expect("unselected lowers").desc.rules.len()
        });
    });

    group.bench_function("lower_core_selection", |b| {
        b.iter(|| {
            let lowered = lower_selected(black_box(&grammar), black_box(&["core".to_owned()]));
            lowered.expect("core lowers").desc.rules.len()
        });
    });

    group.bench_function("parse_core_selection", |b| {
        b.iter(|| {
            let run =
                descent::parse_events(black_box(&core.desc), black_box(&feed), black_box(source));
            run.errors
        });
    });

    group.finish();
}

criterion_group!(benches, bench_dialect_gates);
criterion_main!(benches);
