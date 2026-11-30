//! Criterion suite for the §5.4 row-2 declared sync sets: the surface
//! `sync="tok,…"` key lowering into [`gir_ir::Rule::sync`] and winning
//! over the FOLLOW-derived stop set in `descent_lower::sync_set`, then
//! the engine recovery that consumes the declared set on a malformed
//! document — the same recovery placement control §5.3's `recovery {
//! pair_list { sync=[","] … } }` shape describes.

use criterion::{Criterion, criterion_group, criterion_main};
use descent::parse_events;
use descent_lower::lower;
use gir_syntax::load_grammar;
use lexgen::compile;

/// The declared variant: `group` pins `sync="close"`.
const DECLARED: &str = r#"
language "s" version="1.0.0" extension="s"

tokens {
    open  kind=lit "("
    close kind=lit ")"
    x     kind=lit "x"
    end   kind=lit "$"
    ws    kind=re "[ \t\r\n]+" trivia="true"
}

grammar {
    outer node="true" kind=seq group end
    group node="true" sync="close" kind=seq open inner close
    inner node="true" kind=alt x group
}
"#;

/// The identical grammar without the declaration (the FOLLOW default).
const PLAIN: &str = r#"
language "s" version="1.0.0" extension="s"

tokens {
    open  kind=lit "("
    close kind=lit ")"
    x     kind=lit "x"
    end   kind=lit "$"
    ws    kind=re "[ \t\r\n]+" trivia="true"
}

grammar {
    outer node="true" kind=seq group end
    group node="true" kind=seq open inner close
    inner node="true" kind=alt x group
}
"#;

/// A malformed document with `count` junk tokens between `x` and the
/// end: each junk byte is a placeable-garbage decision for the
/// recovery layer (declared set: consumed inside `group`; inferred:
/// `$` is a sync site and the rest rides the document sweep).
fn malformed_document(count: usize) -> String {
    let mut source = String::with_capacity(count + 8);
    source.push_str("( x ");
    for _ in 0..count {
        source.push('?');
    }
    source.push('$');
    source
}

fn declared_sync(c: &mut Criterion) {
    for (text, label) in [(DECLARED, "declared"), (PLAIN, "inferred")] {
        let grammar = load_grammar(text).expect("fixture loads");
        let lowered = lower(&grammar).expect("fixture lowers");
        let scanner = compile(&grammar).expect("fixture lexes");
        for (count, name) in [(16, "small"), (160, "medium")] {
            let source = malformed_document(count);
            let feed = lowered.feed(&scanner, &source);
            c.bench_function(&format!("declared_sync/recovery_run/{label}/{name}"), |b| {
                b.iter(|| {
                    let run = parse_events(&lowered.desc, &feed, &source);
                    (run.errors, run.tokens.len())
                });
            });
        }
        // The lowering itself: sync-set resolution rides every
        // `lower()` call (name resolution + trivia rejection).
        c.bench_function(&format!("declared_sync/lower/{label}"), |b| {
            b.iter(|| lower(&grammar).expect("fixture lowers").desc.rules.len());
        });
    }
}

criterion_group!(benches, declared_sync);
criterion_main!(benches);
