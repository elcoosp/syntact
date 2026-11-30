//! Criterion suite (roadmap §5.1 principle 5's *"unknown annotations are
//! errors"* gate): the loader's annotation gate over a fully annotated
//! grammar beside the refusal path it added.
//!
//! - `load_clean` — `load()` over a grammar exercising every known key
//!   on all three node types (the gate's scan is a linear walk over the
//!   named entries; this watches its trend against the pre-gate shape,
//!   which did the same lookups minus the set membership test);
//! - `load_refusal` — `load()` over a grammar whose first rule carries
//!   a typo'd key: the refusal constructs the spanned
//!   [`gir_syntax::SurfaceError::UnknownAnnotation`] and aborts the
//!   walk (the named-refusal path the gate exists for).
//!
//! Run-fast config — budgets are enforced by dhat-counted tests, benches
//! exist to watch trends.

use std::hint::black_box;

use criterion::{Criterion, criterion_group, criterion_main};
use gir_syntax::load;

/// The fully annotated fixture: every key the loader reads, on every
/// node type it reads it (the `annotation_gate` test's over-refusal
/// guard fixture).
const ANNOTATED_GRAMMAR: &str = r#"
language "full" version="1.0.0" extension="full" unicode="true" dialects="lts" ir-min="1"

tokens {
    id      kind=re "[a-z]+" node="true"
    semi    kind=lit ";" index-bound=";"
    ws      kind=re "[ \t\r\n]+" trivia="true"
}

grammar {
    doc        kind=seq stmt rep allow-ambiguous="true" margin=25
    stmt       kind=seq id semi reuse="true" wrap-error="true" cold="true" fragile="true" sync="semi" insert="id" dialect="lts" lbp=2 rbp=1 assoc="left"
    list       kind=sep element=stmt separator="," allow-trailing="true" node="true"
}
"#;

/// The same fixture with one typo'd key on the first rule (`reues=` for
/// `reuse=`): the gate's refusal path.
const REFUSING_GRAMMAR: &str = r#"
language "full" version="1.0.0" extension="full"

tokens {
    id      kind=re "[a-z]+" node="true"
}

grammar {
    doc kind=seq id reues="true"
}
"#;

fn bench_annotation_gate(c: &mut Criterion) {
    let mut group = c.benchmark_group("annotation_gate");
    group.bench_function("load_clean", |b| {
        b.iter(|| {
            let doc = load(black_box(ANNOTATED_GRAMMAR)).expect("clean fixture loads");
            black_box(doc.rules.len())
        });
    });
    group.bench_function("load_refusal", |b| {
        b.iter(|| {
            let error = load(black_box(REFUSING_GRAMMAR)).expect_err("the typo'd key refuses");
            black_box(error.to_string())
        });
    });
    group.finish();
}

criterion_group!(benches, bench_annotation_gate);
criterion_main!(benches);
