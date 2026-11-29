//! Criterion suite (roadmap §16.C.2, "per-region grammar switch with
//! context hashes"): the pack-registry's embedded-language switch over
//! a markdown host document — what detecting the fences and re-parsing
//! each region with its own pack costs beside the host parse alone.
//! The outputs are equivalence-gated
//! (`crates/pack-registry/tests/code_regions.rs`); this bench watches
//! trends. Run-fast config — budgets are enforced by dhat-counted
//! tests, benches exist to watch trends.

use std::fmt::Write as _;

use criterion::{Criterion, criterion_group, criterion_main};
use pack_registry::PackRegistry;

/// A markdown document with 16 fenced regions (8 json, 8 toml).
fn document() -> String {
    let mut doc = String::from("# Regions\n\nintro text\n");
    for i in 0..16 {
        if i % 2 == 0 {
            let _ = std::fmt::Write::write_fmt(
                &mut doc,
                format_args!("```json\n{{\"k{i}\": [{i}, {i}]}}\n```\n\n"),
            );
        } else {
            let _ =
                std::fmt::Write::write_fmt(&mut doc, format_args!("```toml\nk{i} = {i}\n```\n\n"));
        }
    }
    doc.push_str("outro\n");
    doc
}

fn bench_code_regions(c: &mut Criterion) {
    let registry = PackRegistry::reference();
    let source = document();

    let mut group = c.benchmark_group("code_regions");

    group.bench_function("markdown_host_parse", |b| {
        b.iter(|| packs_markdown::parse(&source).expect("host parses"));
    });
    group.bench_function("region_switch", |b| {
        b.iter(|| {
            registry
                .parse_code_regions("markdown", &source)
                .expect("regions switch")
        });
    });

    group.finish();
}

criterion_group!(benches, bench_code_regions);
criterion_main!(benches);
