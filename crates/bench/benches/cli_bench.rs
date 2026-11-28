//! Criterion suite for the CLI bench report kernel (roadmap §9.1 row 4,
//! §10.1, §10.2): the per-document measurement (`measure`), budget
//! evaluation (`evaluate`), and the report artifact rendering
//! (`render_json`) over the steady-state JSON corpus — the cost of the
//! `syntact bench` pipeline itself, kept far below the parse cost it
//! reports.

use criterion::{Criterion, criterion_group, criterion_main};

use cli::bench as report;

fn cli_bench(c: &mut Criterion) {
    let source = bench::steady_state_document();
    let docs = vec![report::Doc {
        name: "steady_state.json".to_string(),
        source,
    }];
    let entry = *pack_registry::PackRegistry::reference()
        .get("json")
        .expect("json pack is registered");

    c.bench_function("cli_bench/measure_report", |b| {
        b.iter(|| report::measure(&entry, &docs, 1));
    });

    c.bench_function("cli_bench/evaluate_and_render", |b| {
        let measured = report::measure(&entry, &docs, 1);
        b.iter(|| {
            let rendered = report::evaluate(&measured, &report::plan_budgets(), false);
            report::render_json(&rendered)
        });
    });
}

criterion_group!(benches, cli_bench);
criterion_main!(benches);
