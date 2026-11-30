//! Criterion suite for the §7.5 expected-set diagnostics: the render
//! path (clause + detail composition), the pack's detail-table lookup,
//! and the diag-table push/render surface over a malformed steady-state
//! JSON document — the machinery `syntact trace` and every host that
//! resolves pack diagnostics runs on.

use criterion::{Criterion, criterion_group, criterion_main};
use packs_json::reference;
use runtime_core::diagnostic::{DiagTable, render_detail, render_expected};
use runtime_core::input::Source;

fn diag_expected(c: &mut Criterion) {
    c.bench_function("diag_expected/render_clauses", |b| {
        b.iter(|| {
            for detail in reference::DIAG_DETAILS {
                let _ = render_expected(detail.expected, detail.at_eof);
                let _ = render_detail(detail);
            }
        });
    });

    c.bench_function("diag_expected/resolve_and_render", |b| {
        // The trace-consumer shape: parse, then resolve every emitted
        // diag index to its detail and render its message.
        let broken = "{\"a\" 1}";
        let (events, _ranges, _errors) = reference::parse_events(broken);
        b.iter(|| {
            let mut out = Vec::new();
            for event in &events {
                if let runtime_core::events::Event::Error { diag } = *event {
                    if let Some(detail) = reference::error_detail(diag) {
                        out.push(render_detail(detail));
                    }
                }
            }
            out
        });
    });

    c.bench_function("diag_expected/table_render_snippet", |b| {
        let broken = "{\"a\" 1}";
        let mut table = DiagTable::default();
        for detail in reference::DIAG_DETAILS {
            table.push_with_detail(detail.base, 0..8, detail);
        }
        let src = Source::from_str_unchecked(broken);
        b.iter(|| {
            for idx in 0..table.len() as u32 {
                let _ = table.render(idx, &src);
            }
        });
    });
}

criterion_group!(benches, diag_expected);
criterion_main!(benches);
