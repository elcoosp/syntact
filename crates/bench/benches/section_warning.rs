//! Criterion suite (roadmap §5.1 principle 5's *"unknown sections are
//! warnings (forward-compat)"* contract): the loader's warning path
//! beside the clean path it replaced a refusal with.
//!
//! - `load_clean` — `load()` over the three-section package the loader
//!   models (the base path every grammar pays);
//! - `load_forward_compat` — `load()` over the same package plus six
//!   §5.2 sections from a future compiler (`manifest`/`scanner`/
//!   `recovery`/`incremental`/`indexing`/`queries`): each is spanned,
//!   recorded on [`gir_syntax::GirDoc::warnings`], and skipped — the
//!   walk never interprets a future section's body.
//!
//! Run-fast config — budgets are enforced by dhat-counted tests, benches
//! exist to watch trends.

use std::hint::black_box;

use criterion::{Criterion, criterion_group, criterion_main};
use gir_syntax::load;

/// The three-section package the loader fully models.
const KNOWN_SECTIONS: &str = r#"
language "tiny" version="1.0.0" extension="tiny"

tokens {
    id kind=re "[a-z]+" node="true"
}

grammar {
    doc kind=seq id
}
"#;

/// The same package with six §5.2 sections the loader does not model
/// yet: the forward-compat path records and skips each one.
const FORWARD_COMPAT_PACKAGE: &str = r#"
language "tiny" version="1.0.0" extension="tiny"

manifest {
    profile opt-level="2"
}
scanner {
    modes stack="normal"
}
recovery {
    value sync="]"
}
incremental {
    reuse margin=25
}
indexing {
    scope enable="true"
}
queries {
    symbols pattern="(doc (id) @n)"
}

tokens {
    id kind=re "[a-z]+" node="true"
}

grammar {
    doc kind=seq id
}
"#;

fn bench_section_warning(c: &mut Criterion) {
    let mut group = c.benchmark_group("section_warning");
    group.bench_function("load_clean", |b| {
        b.iter(|| {
            let doc = load(black_box(KNOWN_SECTIONS)).expect("clean fixture loads");
            black_box((doc.rules.len(), doc.warnings.len()))
        });
    });
    group.bench_function("load_forward_compat", |b| {
        b.iter(|| {
            let doc = load(black_box(FORWARD_COMPAT_PACKAGE)).expect("the package loads");
            black_box((doc.rules.len(), doc.warnings.len()))
        });
    });
    group.finish();
}

criterion_group!(benches, bench_section_warning);
criterion_main!(benches);
