//! Criterion suite for the §7.5 missing markers: the recovery path that
//! turns a missing mandatory item (a value before a sync-protected
//! closer, a closer before end of input) into a zero-width
//! [`runtime_core::MISSING_KIND`] token at `prev_token_end`, then the
//! tree integration that carries it — render, cost, and the marker
//! spans a host (pack-LSP outline shape) reads back off the tree.

use std::fmt::Write as _;

use criterion::{Criterion, criterion_group, criterion_main};
use descent::{green_tree, parse_events};
use descent_lower::{JSON_GRAMMAR, lower};
use gir_syntax::load_grammar;
use lexgen::compile;
use runtime_core::input::Source;
use runtime_core::tree::ERROR_COST_PER_MISSING;

/// A malformed steady-state fixture: the valid document with every
/// object's `"k1": 1.5` member's value dropped — one missing-marker
/// site per object (the `,` closer is sync-protected, the value is
/// mandatory).
fn malformed_document(count: usize) -> String {
    let mut source = String::with_capacity(count * 40 + 2);
    source.push('{');
    for index in 0..count {
        if index > 0 {
            source.push(',');
        }
        let _ = writeln!(
            source,
            "\"o{index}\": {{\"k0\": {index}, \"k1\": , \"k2\": \"xxxx\"}}"
        );
    }
    source.push_str("\n}\n");
    source
}

fn missing_markers(c: &mut Criterion) {
    let grammar = load_grammar(JSON_GRAMMAR).expect("fixture loads");
    let lowered = lower(&grammar).expect("fixture lowers");
    let scanner = compile(&grammar).expect("fixture lexes");
    for (count, name) in [(16, "small"), (160, "medium")] {
        let source = malformed_document(count);
        let feed = lowered.feed(&scanner, &source);
        let markers = source.matches("\"k1\": ,").count();
        c.bench_function(&format!("missing_markers/recover_run/{name}"), |b| {
            b.iter(|| {
                let run = parse_events(&lowered.desc, &feed, &source);
                (run.errors, run.tokens.len())
            });
        });
        let run = parse_events(&lowered.desc, &feed, &source);
        c.bench_function(&format!("missing_markers/tree_build_render/{name}"), |b| {
            b.iter(|| {
                let tree = green_tree(&run, &source, packs_json::reference::ROOT_KIND, 14)
                    .expect("tree integration never fails structurally");
                let rendered = tree.render(&Source::from_str_unchecked(&source));
                (tree.error_cost, rendered.len())
            });
        });
        // Sanity: the fixture really exercises the marker path (the
        // per-object marker count matches the dropped values, and the
        // tree carries exactly the missing-token costs).
        let tree = green_tree(&run, &source, packs_json::reference::ROOT_KIND, 14)
            .expect("tree integration never fails structurally");
        assert_eq!(
            tree.error_cost,
            u32::try_from(markers).unwrap_or(u32::MAX) * ERROR_COST_PER_MISSING,
            "one missing-token cost per dropped value"
        );
    }
}

criterion_group!(benches, missing_markers);
criterion_main!(benches);
