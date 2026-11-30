//! Criterion suite for the §11.3 coverage snapshot: the corpus-driven
//! gate run per pack (cold) and the single-case gate cost — the numbers
//! the dashboard refresh spends. Criterion defaults — the budgets live
//! in the dhat-counted tests, benches watch trends.

use criterion::{Criterion, criterion_group, criterion_main};
use harness::Corpus;
use harness::coverage::{corpus_text, run_pack};

fn coverage_all_packs(c: &mut Criterion) {
    c.bench_function("pack_metrics/run_all_packs", |b| {
        b.iter(|| {
            let registry = pack_registry::PackRegistry::reference();
            for entry in registry.entries() {
                let corpus = Corpus::parse(corpus_text(entry.name).expect("embedded corpus"))
                    .expect("parses");
                let cover = run_pack(
                    entry.name,
                    entry.parse,
                    entry.parse_events,
                    entry.root_kind,
                    &corpus,
                );
                assert!(cover.all_green, "{} drifted", entry.name);
            }
        });
    });
}

fn coverage_single_pack(c: &mut Criterion) {
    let registry = pack_registry::PackRegistry::reference();
    let entry = registry.get("json").expect("json registered");
    let corpus = Corpus::parse(corpus_text("json").expect("json corpus")).expect("parses");
    c.bench_function("pack_metrics/run_pack/json_corpus", |b| {
        b.iter(|| {
            run_pack(
                entry.name,
                entry.parse,
                entry.parse_events,
                entry.root_kind,
                &corpus,
            )
        });
    });
}

criterion_group!(benches, coverage_all_packs, coverage_single_pack);
criterion_main!(benches);
