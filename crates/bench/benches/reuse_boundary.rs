//! Criterion suite (roadmap §5.4 row 3's `@reuse` / §6.1 pass 9's
//! *"Reuse-boundary inference — choose node kinds worth
//! `parse_state`-stamping"*): the reuse-boundary gate's costs beside the
//! plain region edit.
//!
//! - `boundary_gated_clear` — the gate over a declared boundary (the
//!   pass-through case: what the predicate adds to the plain region
//!   edit);
//! - `boundary_gated_refused` — the gate over an undeclared boundary
//!   (the refusal case: the credit zeroes and the region reparses
//!   fresh);
//! - `region_gated_same_pack` — the un-gated region edit for
//!   comparison.
//!
//! The outputs are equivalence-gated
//! (`crates/incremental/tests/reuse_boundary.rs`); this bench watches
//! trends. Run-fast config — budgets are enforced by dhat-counted
//! tests, benches exist to watch trends.

use std::hint::black_box;

use criterion::{Criterion, criterion_group, criterion_main};
use incremental::{ContextHash, Edit, Engine};
use pack_registry::PackRegistry;

/// The json region body the benches edit (a real pack stream via the
/// registry's parse side table).
fn body() -> String {
    "{\"name\": \"syntact\", \"tags\": [\"a\", \"b\"], \"n\": 42}\n".to_string()
}

fn bench_reuse_boundary(c: &mut Criterion) {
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

    let mut group = c.benchmark_group("reuse_boundary");

    group.bench_function("boundary_gated_clear", |b| {
        b.iter(|| {
            let outcome = engine.incremental_edit_with_region_boundary(
                black_box(&source),
                black_box(&tokens),
                json_key,
                black_box(edit.clone()),
                &[],
                json_key,
                true,
            );
            (outcome.rejection.is_none(), outcome.stats.fast_path_hits)
        });
    });

    group.bench_function("boundary_gated_refused", |b| {
        b.iter(|| {
            let outcome = engine.incremental_edit_with_region_boundary(
                black_box(&source),
                black_box(&tokens),
                json_key,
                black_box(edit.clone()),
                &[],
                json_key,
                false,
            );
            (outcome.rejection, outcome.stats.reused_tokens)
        });
    });

    group.bench_function("region_gated_same_pack", |b| {
        b.iter(|| {
            let outcome = engine.incremental_edit_with_region(
                black_box(&source),
                black_box(&tokens),
                json_key,
                black_box(edit.clone()),
                &[],
                json_key,
            );
            (outcome.rejection.is_none(), outcome.stats.fast_path_hits)
        });
    });

    group.finish();
}

criterion_group!(benches, bench_reuse_boundary);
criterion_main!(benches);
