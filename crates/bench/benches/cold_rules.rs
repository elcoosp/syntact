//! Criterion suite for the §5.4 row-5 cold placement: the recovery
//! path the `#[cold]` attribute names — the interpreter's `recover`/
//! `recover_step` (auto-cold without any grammar annotation) over
//! malformed documents, plus the emission itself (a cold-annotated
//! grammar's `emit_crate` cost, the placement writes `#[cold]` lines).
//! Placement is a hint, not a claimed win — this suite pins the
//! cold-path cost shape so the annotation's turf stays measured.

use codegen_rust::emit_crate;
use criterion::{Criterion, criterion_group, criterion_main};
use descent::parse_events;
use descent_lower::lower;
use gir_syntax::load_grammar;
use lexgen::compile as lex_compile;

/// The cold-annotated grammar (`group` carries `cold="true"`).
const COLD_GRAMMAR: &str = r#"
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
    group node="true" cold="true" kind=seq open inner close
    inner node="true" kind=alt x group
}
"#;

/// A malformed document: `count` nested broken groups, each one a
/// recovery site (the `$` junk is placeable garbage for `group`, the
/// missing closers ride the marker path).
fn malformed_document(count: usize) -> String {
    let mut source = String::with_capacity(count * 4 + 4);
    for _ in 0..count {
        source.push_str("( x ");
    }
    source.push('$');
    source
}

fn cold_rules(c: &mut Criterion) {
    let grammar = load_grammar(COLD_GRAMMAR).expect("fixture loads");
    let lowered = lower(&grammar).expect("fixture lowers");
    let scanner = lex_compile(&grammar).expect("fixture lexes");

    for (count, name) in [(8, "small"), (64, "medium")] {
        let source = malformed_document(count);
        let feed = lowered.feed(&scanner, &source);
        c.bench_function(&format!("cold_rules/recovery_run/{name}"), |b| {
            b.iter(|| {
                let run = parse_events(&lowered.desc, &feed, &source);
                (run.errors, run.tokens.len())
            });
        });
    }

    // The emission with placement: the `#[cold]` lines ride the
    // emitted parser source (one per cold rule + the auto-cold pair).
    c.bench_function("cold_rules/emit_crate", |b| {
        b.iter(|| {
            let emitted = emit_crate(&lowered, &scanner, "s", "1.0.0").expect("emits");
            emitted
                .file("src/parser.rs")
                .expect("parser emitted")
                .matches("#[cold]")
                .count()
        });
    });
}

criterion_group!(benches, cold_rules);
criterion_main!(benches);
