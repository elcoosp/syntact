//! Criterion suite (roadmap §5.4 row 3's `margin` / §7.7's lezer
//! lookahead-margin predicate — "`end + recorded_lookahead_margin <
//! fragment.to`"): the margin gate's costs beside the plain region
//! edit.
//!
//! - `margin_gated_clear` — the gate with the edit beyond the peeked
//!   window (the pass-through case: what the predicate adds to the
//!   plain region edit);
//! - `margin_gated_refused` — the gate with the edit inside the peeked
//!   window (the refusal case: the credit zeroes and the region
//!   reparses fresh);
//! - `region_gated_same_pack` — the un-gated region edit for
//!   comparison.
//!
//! The outputs are equivalence-gated
//! (`crates/incremental/tests/lookahead_margin.rs`); this bench watches
//! trends. Run-fast config — budgets are enforced by dhat-counted
//! tests, benches exist to watch trends.

use std::hint::black_box;

use criterion::{Criterion, criterion_group, criterion_main};
use incremental::{ContextHash, Edit, Engine};
use pack_registry::PackRegistry;

/// The json region body the benches edit (a real pack stream via the
/// registry's parse side table): the reused object, the whitespace gap
/// its parse peeked over, then the stream's continuation.
fn body() -> String {
    "{\"name\": \"syntact\"}      , \"tags\": [\"a\", \"b\"]\n".to_string()
}

fn bench_lookahead_margin(c: &mut Criterion) {
    let registry = PackRegistry::reference();
    let entry = registry.get("json").expect("json registered");
    let engine = Engine {
        lexer: &incremental::engine::ParseLexer {
            parse: move |src| (entry.parse_events)(src).1,
        },
    };
    let source = body();
    let tokens = engine.lexer.lex(&source);
    // The reused subtree's boundary: one past the object's closing
    // brace, where the peek began; the declared margin guards five
    // bytes past it.
    let region_end = "{\"name\": \"syntact\"}".len() as u32;
    let json_key = ContextHash::region("json");
    let inside = Edit::replace(
        usize::try_from(region_end).expect("region end fits usize") + 2,
        usize::try_from(region_end).expect("region end fits usize") + 5,
        "   ",
    );
    let beyond = Edit::replace(
        usize::try_from(region_end).expect("region end fits usize") + 8,
        usize::try_from(region_end).expect("region end fits usize") + 11,
        "   ",
    );

    let mut group = c.benchmark_group("lookahead_margin");

    group.bench_function("margin_gated_clear", |b| {
        b.iter(|| {
            let outcome = engine.incremental_edit_with_region_margin(
                black_box(&source),
                black_box(&tokens),
                json_key,
                black_box(beyond.clone()),
                &[],
                json_key,
                region_end,
                5,
            );
            (outcome.rejection.is_none(), outcome.stats.fast_path_hits)
        });
    });

    group.bench_function("margin_gated_refused", |b| {
        b.iter(|| {
            let outcome = engine.incremental_edit_with_region_margin(
                black_box(&source),
                black_box(&tokens),
                json_key,
                black_box(inside.clone()),
                &[],
                json_key,
                region_end,
                5,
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
                black_box(inside.clone()),
                &[],
                json_key,
            );
            (outcome.rejection.is_none(), outcome.stats.fast_path_hits)
        });
    });

    group.finish();
}

criterion_group!(benches, bench_lookahead_margin);
criterion_main!(benches);
