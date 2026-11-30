//! The IR schema version gate on the surface (roadmap §5.1 principle 5
//! TDD: *"Versioned + feature-gated. The IR has a schema version;
//! packages declare `ir_min`/`ir_max`; unknown annotations are errors,
//! unknown sections are warnings (forward-compat)."*).
//!
//! The unknown-section half shipped with the loader as a warning
//! ([`gir_syntax::SurfaceWarning::UnknownSection`]; unknown annotation
//! KEYS refused via `SurfaceError::UnknownAnnotation` — see
//! `annotation_gate.rs`, section warnings pinned in
//! `section_warnings.rs`), and this suite pins the versioning half: the
//! canonical IR schema version ([`gir_ir::SCHEMA_VERSION`]) and the
//! package's declared range — the `language` node's `ir-min=`/`ir-max=`
//! keys.
//!
//! The forward-compat contract (and the semver policy's "new surface
//! syntax must load old documents unchanged"): keys absent means no
//! constraint — any schema loads. A declared range that does not include
//! the loader's schema version is a reference error at the `language`
//! node's span, and both keys render back (round-trip).

use gir_ir::SCHEMA_VERSION;
use gir_syntax::{SurfaceError, load, load_grammar, render};

/// The body of a minimal grammar (one alt of two tokens).
const BODY: &str = r#"

tokens {
    id kind=re "[a-z]+" node="true"
    ws kind=re "[ \t\r\n]+" trivia="true"
}

grammar {
    doc node="true" kind=seq id
}
"#;

/// A whole grammar document with the declared schema range in its
/// `language` header (byte-identical to the canonical rendering, so the
/// round-trip assertion can compare spans too).
fn grammar(range: &str) -> String {
    format!("language \"tiny\" version=\"1.0.0\" extension=\"tiny\"{range}{BODY}")
}

#[test]
fn the_ir_carries_a_schema_version() {
    // §5.1 principle 5: "The IR has a schema version" — the loader's
    // range gate reads it at runtime: a package declaring exactly this
    // version admits the grammar (and the refusal test below pins the
    // excluding direction).
    let declared = SCHEMA_VERSION.to_string();
    let doc = load(&grammar(&format!(" ir-min=\"{declared}\""))).expect("the schema loads");
    assert_eq!(doc.language.ir_min, Some(SCHEMA_VERSION));
}

#[test]
fn absent_keys_load_unchanged() {
    // Forward-compat (and the semver policy's "new surface syntax must
    // load old documents unchanged"): no declared range = no constraint.
    let doc = load(&grammar("")).expect("plain grammar loads");
    assert!(doc.language.ir_min.is_none());
    assert!(doc.language.ir_max.is_none());
    assert!(
        load_grammar(&grammar("")).is_ok(),
        "the plain grammar lowers unchanged"
    );
}

#[test]
fn the_declared_range_parses_and_round_trips() {
    let source = grammar(&format!(
        " ir-min=\"{SCHEMA_VERSION}\" ir-max=\"{SCHEMA_VERSION}\""
    ));
    let doc = load(&source).expect("ranged grammar loads");
    assert_eq!(doc.language.ir_min, Some(SCHEMA_VERSION));
    assert_eq!(doc.language.ir_max, Some(SCHEMA_VERSION));
    // The canonical renderer emits both keys — the round-trip contract
    // the semver policy freezes.
    let rendered = render(&doc);
    assert!(
        rendered.contains(&format!("ir-min=\"{SCHEMA_VERSION}\"")),
        "ir-min renders back:\n{rendered}"
    );
    assert!(
        rendered.contains(&format!("ir-max=\"{SCHEMA_VERSION}\"")),
        "ir-max renders back:\n{rendered}"
    );
    let reloaded = load(&rendered).expect("rendered grammar reloads");
    assert_eq!(
        render(&reloaded),
        rendered,
        "the rendered grammar is a round-trip fixpoint"
    );
}

#[test]
fn a_range_excluding_the_schema_refuses() {
    // The forward-compat gate: a package pinned to a schema the loader
    // does not implement is an error at the `language` node's span —
    // not a silent mis-parse.
    let future = grammar(&format!(
        " ir-min=\"{}\" ir-max=\"{}\"",
        SCHEMA_VERSION + 1,
        SCHEMA_VERSION + 5
    ));
    let err = load_grammar(&future).expect_err("a future schema refuses");
    assert!(
        matches!(err, SurfaceError::SchemaRange { .. }),
        "the refusal is the schema-range error: {err:?}"
    );
    let SurfaceError::SchemaRange { range, actual, .. } = err else {
        unreachable!("checked above");
    };
    assert_eq!(range, (SCHEMA_VERSION + 1, SCHEMA_VERSION + 5));
    assert_eq!(actual, SCHEMA_VERSION);

    // An open-ended lower bound (only `ir-min`) participates the same way.
    let only_min = grammar(&format!(" ir-min=\"{}\"", SCHEMA_VERSION + 1));
    assert!(
        matches!(
            load_grammar(&only_min),
            Err(SurfaceError::SchemaRange { .. })
        ),
        "ir-min alone gates the range"
    );
}

#[test]
fn a_range_including_the_schema_loads() {
    let straddle = grammar(&format!(
        " ir-min=\"{}\" ir-max=\"{}\"",
        SCHEMA_VERSION.saturating_sub(1),
        SCHEMA_VERSION + 1
    ));
    let doc = load(&straddle).expect("a straddling range loads");
    assert_eq!(doc.language.ir_min, Some(SCHEMA_VERSION.saturating_sub(1)));
    assert_eq!(doc.language.ir_max, Some(SCHEMA_VERSION + 1));
    assert!(
        load_grammar(&straddle).is_ok(),
        "the straddling range lowers"
    );
}

#[test]
fn a_non_numeric_bound_is_a_shape_error() {
    let bad = grammar(" ir-min=\"one\"");
    assert!(
        matches!(load_grammar(&bad), Err(SurfaceError::BadValue { .. })),
        "a non-numeric bound is a BadValue shape error"
    );
}
