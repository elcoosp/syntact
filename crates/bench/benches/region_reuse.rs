//! Criterion suite (roadmap §16.C.2's context-hash half, "per-region
//! grammar switch with context hashes"; §7.7's reuse predicate list —
//! "context hash matches (lezer)"): the region-switch reuse gate's
//! costs beside the plain edit.
//!
//! - `region_gated_same_pack` — the gate with equal keys on both walks
//!   (the pass-through case: what checking the keys adds to the plain
//!   edit over the same single-token region edit);
//! - `region_gated_switch` — the gate with a switched key (the refusal
//!   case: the region relexes fresh under its new pack);
//! - `region_key_derivation` — `ContextHash::region` itself (the digest
//!   per resolved pack, computed once per region pairing).
//!
//! The outputs are equivalence-gated
//! (`crates/incremental/tests/region_gate.rs`,
//! `crates/cli/tests/region_reuse.rs`); this bench watches trends.
//! Run-fast config — budgets are enforced by dhat-counted tests,
//! benches exist to watch trends.

use std::hint::black_box;

use criterion::{Criterion, criterion_group, criterion_main};
use incremental::{ContextHash, Edit, Engine};
use pack_registry::PackRegistry;

/// The json region body the benches edit (a real pack stream via the
/// registry's parse side table).
fn body() -> String {
    "{\"name\": \"syntact\", \"tags\": [\"a\", \"b\"], \"n\": 42}\n".to_string()
}

fn bench_region_reuse(c: &mut Criterion) {
    let registry = PackRegistry::reference();
    let entry = registry.get("json").expect("json registered");
    let engine = Engine {
        lexer: &incremental::engine::ParseLexer {
            parse: move |src| (entry.parse_events)(src).1,
        },
    };
    let source = body();
    let tokens = engine.lexer.lex(&source);
    let start = source.find("42").expect("fixture number");
    let edit = Edit::replace(start, start + 2, "43");
    let json_key = ContextHash::region("json");
    let toml_key = ContextHash::region("toml");

    let mut group = c.benchmark_group("region_reuse");

    group.bench_function("region_gated_same_pack", |b| {
        b.iter(|| {
            engine.incremental_edit_with_region(
                black_box(&source),
                black_box(&tokens),
                json_key,
                black_box(edit.clone()),
                &[],
                json_key,
            )
        });
    });
    group.bench_function("region_gated_switch", |b| {
        b.iter(|| {
            engine.incremental_edit_with_region(
                black_box(&source),
                black_box(&tokens),
                json_key,
                black_box(edit.clone()),
                &[],
                toml_key,
            )
        });
    });
    group.bench_function("region_key_derivation", |b| {
        b.iter(|| ContextHash::region(black_box("json")));
    });

    group.finish();
}

criterion_group!(benches, bench_region_reuse);
criterion_main!(benches);
