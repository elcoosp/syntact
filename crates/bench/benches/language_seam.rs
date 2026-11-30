//! Criterion suite for the `Language` trait seam (roadmap §8's trait
//! sketch + §9.5's contract): the trait face must be free — parse
//! dispatch through [`runtime_core::language::parse_fn`]'s monomorphized
//! bridge and through the trait-built registry entry costs exactly what
//! the pack's own structural fn costs. Criterion defaults — the budgets
//! live in the dhat-counted tests, benches watch trends.

use criterion::{Criterion, criterion_group, criterion_main};
use runtime_core::language::parse_fn;

fn parse_dispatch(c: &mut Criterion) {
    let source = bench::steady_state_document();
    // The trait bridge (monomorphized per pack — a plain fn item).
    let bridge = parse_fn::<packs_json::Json>();
    c.bench_function("language_seam/parse/via_bridge", |b| {
        b.iter(|| bridge(&source));
    });
    // The pack's own structural fn — the cost floor the bridge must match.
    c.bench_function("language_seam/parse/direct", |b| {
        b.iter(|| packs_json::parse(&source));
    });
    // The registry entry (built through `PackEntry::for_language`).
    let registry = pack_registry::PackRegistry::reference();
    let entry = registry.get("json").expect("json registered");
    c.bench_function("language_seam/parse/via_registry_entry", |b| {
        b.iter(|| (entry.parse)(&source));
    });
}

criterion_group!(benches, parse_dispatch);
criterion_main!(benches);
