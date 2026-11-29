//! Criterion suite for the CLI fuzz invariant harness (roadmap §9.1 row
//! 8, §11.1.5): the per-case cost of the six invariant families
//! (safety, lexer determinism, incremental equivalence, losslessness,
//! recovery determinism, query determinism) over the steady-state JSON
//! corpus — the harness's throughput, i.e. how much mutation-testing a
//! CI run budgets.

use criterion::{Criterion, criterion_group, criterion_main};

use cli::fuzz as harness;
use cli::fuzz::Doc;

fn cli_fuzz(c: &mut Criterion) {
    let source = bench::steady_state_document();
    let docs = vec![Doc {
        name: "steady_state.json".to_string(),
        source,
    }];
    let entry = *pack_registry::PackRegistry::reference()
        .get("json")
        .expect("json pack is registered");

    c.bench_function("cli_fuzz/harness_32_cases", |b| {
        b.iter(|| harness::run(&entry, &docs, 32, 42));
    });

    c.bench_function("cli_fuzz/harness_128_cases", |b| {
        b.iter(|| harness::run(&entry, &docs, 128, 42));
    });
}

criterion_group!(benches, cli_fuzz);
criterion_main!(benches);
