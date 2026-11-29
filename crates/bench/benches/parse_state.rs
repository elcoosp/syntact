//! Criterion suites (roadmap §7.4 "Parse states ride along", ADR-005,
//! issue 045's named remaining gap): the parse-state stamp seam's costs.
//!
//! - `stamp_walk_per_token` — `lr_shadow::stamp::shift_states` over the
//!   JSON fixture's feed (the derivation runs off the descent hot path,
//!   once per document; this is its per-token price);
//! - `stamped_green_tree` — `descent::green_tree_with_states` vs the
//!   plain `green_tree` on the same run (what driving the stamps through
//!   the sink adds);
//! - `state_gated_edit` — the reuse engine with the §7.7 state gate vs
//!   the plain edit on the same single-token edit (what consuming the
//!   stamps costs on top of the fast path).
//!
//! Outputs are equivalence-gated per path
//! (`crates/lr-shadow/tests/stamp.rs`,
//! `crates/descent/tests/parse_state.rs`,
//! `crates/incremental/tests/parse_state.rs`); these benches watch
//! trends. Run-fast config — budgets are enforced by dhat-counted tests,
//! benches exist to watch trends.

use std::fmt::Write as _;
use std::sync::Arc;

use criterion::{Criterion, criterion_group, criterion_main};
use descent_lower::{JSON_GRAMMAR, Lowered, lower};
use gir_syntax::load_grammar;
use incremental::engine::ParseLexer;
use incremental::{Edit, Engine};
use lr_shadow::lower::Look;
use lr_shadow::stamp::shift_states;

/// The fixture pipeline: lowering + scanner + automaton + Look map.
struct Pipeline {
    lowered: Lowered,
    scanner: lexgen::Scanner,
    automaton: Arc<lr_shadow::Automaton>,
    look_of_kind: Vec<Look>,
}

impl Pipeline {
    fn new() -> Self {
        let grammar = Arc::new(load_grammar(JSON_GRAMMAR).expect("fixture loads"));
        let lowered = lower(&grammar).expect("fixture lowers");
        let scanner = lexgen::compile(&grammar).expect("fixture lexes");
        let automaton = Arc::new(lr_shadow::Automaton::build(&grammar));
        // The test-all discipline: non-trivia tokens by kind, bad/trivia
        // through the stranger sentinel.
        let stranger = Look(u32::MAX - 1);
        let mut look_of_kind = vec![stranger; usize::from(lowered.bad_kind) + 1];
        for (index, &kind) in lowered.kind_of_token.iter().enumerate() {
            if grammar.tokens[index].trivia {
                continue;
            }
            look_of_kind[usize::from(kind)] = Look::token(gir_ir::TokenId(
                u16::try_from(index).expect("token count fits u16"),
            ));
        }
        Self {
            lowered,
            scanner,
            automaton,
            look_of_kind,
        }
    }

    /// The feed mapped into the automaton's alphabet.
    fn looks(&self, feed: &[(u16, std::ops::Range<u32>)]) -> Vec<Look> {
        feed.iter()
            .map(|(kind, _)| self.look_of_kind[usize::from(*kind)])
            .collect()
    }

    /// A mid-sized JSON document (the interning suite's shape).
    fn document() -> String {
        let mut doc = String::from("{");
        for i in 0..32 {
            if i > 0 {
                doc.push(',');
            }
            let _ = write!(doc, "\"key{i}\": [{i}, {i}, {i}]");
        }
        doc.push('}');
        doc
    }
}

fn bench_parse_state(c: &mut Criterion) {
    let pipeline = Pipeline::new();
    let source = Pipeline::document();
    let feed = pipeline.lowered.feed(&pipeline.scanner, &source);
    let looks = pipeline.looks(&feed);
    let trivia = pipeline.lowered.trivia_kind.expect("fixture has trivia");

    let mut group = c.benchmark_group("parse_state");

    group.bench_function("stamp_walk_per_token", |b| {
        b.iter(|| shift_states(&pipeline.automaton, &looks).expect("clean JSON accepts"));
    });

    let run = descent::parse_events(&pipeline.lowered.desc, &feed, &source);
    let states = shift_states(&pipeline.automaton, &looks).expect("clean JSON accepts");
    group.bench_function("stamped_green_tree", |b| {
        b.iter(|| {
            descent::green_tree_with_states(
                &run,
                &source,
                packs_json::reference::ROOT_KIND,
                trivia,
                &states,
            )
            .expect("stamped tree integration")
        });
    });
    group.bench_function("plain_green_tree", |b| {
        b.iter(|| {
            descent::green_tree(&run, &source, packs_json::reference::ROOT_KIND, trivia)
                .expect("tree integration")
        });
    });

    // The state-gated reuse edit vs the plain edit (same single-token
    // damage; the fresh states the gate compares come from the same
    // shadow walk over the new source). The lexer closure owns the
    // lowering + scanner — their last uses are above, so they move.
    let old = source.clone();
    let key = old.find("\"key5\"").expect("fixture key");
    let edit = Edit::replace(key, key + 6, "\"ky42\"");
    let new_source = edit.apply(&old);
    let fresh_feed = pipeline.lowered.feed(&pipeline.scanner, &new_source);
    let fresh_states =
        shift_states(&pipeline.automaton, &pipeline.looks(&fresh_feed)).expect("accepts");

    let Pipeline {
        lowered, scanner, ..
    } = pipeline;
    let lexer = ParseLexer {
        parse: move |source: &str| lowered.feed(&scanner, source),
    };
    let engine = Engine { lexer: &lexer };

    group.bench_function("state_gated_edit", |b| {
        b.iter(|| {
            engine.incremental_edit_with_states(
                &old,
                &feed,
                &states,
                edit.clone(),
                &[],
                &fresh_states,
            )
        });
    });
    group.bench_function("plain_edit", |b| {
        b.iter(|| engine.incremental_edit(&old, &feed, edit.clone()));
    });

    group.finish();
}

criterion_group!(benches, bench_parse_state);
criterion_main!(benches);
