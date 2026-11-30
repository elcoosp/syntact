//! Criterion suite for the §5.4 row-2 declared insertion sets: the
//! surface `insert="tok,…"` key lowering into [`gir_ir::Rule::insert`]
//! and riding `descent_lower`'s rule descriptors, then the engine's
//! missing-marker arm that materializes the first declared candidate
//! as a typed zero-width marker — §5.3's recovery-block shape
//! (`value { sync=[…] insert=[true, false, null] }`) on a malformed
//! document stream.

use criterion::{Criterion, criterion_group, criterion_main};
use descent::parse_events;
use descent_lower::lower;
use gir_syntax::load_grammar;
use lexgen::compile;

/// The declared variant: `value` pins `insert="kw_true,kw_false"`.
const DECLARED: &str = r#"
language "s" version="1.0.0" extension="s"

tokens {
    lparen   kind=lit "("
    rparen   kind=lit ")"
    kw_true  kind=lit "true"
    kw_false kind=lit "false"
    ws       kind=re "[ \t\r\n]+" trivia="true"
}

grammar {
    outer node="true" kind=seq lparen value rparen
    value node="true" insert="kw_true,kw_false" kind=seq kw_true kw_false
}
"#;

/// The identical grammar without the declaration (the generic marker).
const PLAIN: &str = r#"
language "s" version="1.0.0" extension="s"

tokens {
    lparen   kind=lit "("
    rparen   kind=lit ")"
    kw_true  kind=lit "true"
    kw_false kind=lit "false"
    ws       kind=re "[ \t\r\n]+" trivia="true"
}

grammar {
    outer node="true" kind=seq lparen value rparen
    value node="true" kind=seq kw_true kw_false
}
"#;

/// A malformed document with `count` incomplete values: every `( true )`
/// misses its mandatory `false` before the protected closer, so each is
/// one missing-item site — a declared-candidate selection on the
/// declared grammar, a generic MISSING sentinel on the plain one.
fn malformed_document(count: usize) -> String {
    let mut source = String::with_capacity(count * 9);
    for _ in 0..count {
        source.push_str("( true ) ");
    }
    source
}

fn declared_insert(c: &mut Criterion) {
    for (text, label) in [(DECLARED, "declared"), (PLAIN, "generic")] {
        let grammar = load_grammar(text).expect("fixture loads");
        let lowered = lower(&grammar).expect("fixture lowers");
        let scanner = compile(&grammar).expect("fixture lexes");
        for (count, name) in [(8, "small"), (64, "medium")] {
            let source = malformed_document(count);
            let feed = lowered.feed(&scanner, &source);
            c.bench_function(&format!("declared_insert/marker_run/{label}/{name}"), |b| {
                b.iter(|| {
                    let run = parse_events(&lowered.desc, &feed, &source);
                    (run.errors, run.tokens.len())
                });
            });
        }
        // The lowering itself: candidate resolution rides every
        // `lower()` call (name resolution + trivia rejection).
        c.bench_function(&format!("declared_insert/lower/{label}"), |b| {
            b.iter(|| lower(&grammar).expect("fixture lowers").desc.rules.len());
        });
    }
}

criterion_group!(benches, declared_insert);
criterion_main!(benches);
