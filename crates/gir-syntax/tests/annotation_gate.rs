//! The unknown-annotation gate on the surface (roadmap §5.1 principle 5
//! TDD: *"Versioned + feature-gated. The IR has a schema version;
//! packages declare `ir_min`/`ir_max`; unknown annotations are errors,
//! unknown sections are warnings (forward-compat)."*).
//!
//! Plan line pinned (§5.1 principle 5): *"unknown annotations are
//! errors"*. The loader has warned-and-skipped unknown **sections**
//! ([`gir_syntax::SurfaceWarning::UnknownSection`], pinned in
//! `section_warnings.rs`) and refused unknown **kinds**
//! ([`SurfaceError::UnknownKind`]) since issue 004 — but a misspelled
//! annotation **key** (`nod="true"` for `node="true"`) matched no handler
//! and was silently dropped: the load succeeded and the annotation never
//! reached the IR. This suite pins the gate: every named entry on a
//! `language` node, a token entry, a rule entry, or a section node must
//! be a key the loader reads, or the load refuses with
//! [`SurfaceError::UnknownAnnotation`] at the entry's span — the
//! compiler never silently skips an annotation.
//!
//! Boundary (§5.1 principle 3 territory, deliberately not this gate): a
//! key the loader reads but that does not apply to the entry's rule kind
//! (`element=` on a `(seq)` rule) is an inference-vs-hint disagreement,
//! not an unknown annotation.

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

/// A whole grammar document with an annotation slot in its `language`
/// header.
fn grammar(language_annotation: &str) -> String {
    format!("language \"tiny\" version=\"1.0.0\" extension=\"tiny\"{language_annotation}{BODY}")
}

#[test]
fn a_typoed_language_annotation_refuses() {
    // `unicod=` is a misspelling of `unicode=` — the loader reads no
    // such key, so the load refuses instead of silently ignoring it.
    let text = grammar(" unicod=\"true\"");
    let error = load(&text).expect_err("the typo refuses");
    match error {
        SurfaceError::UnknownAnnotation { name, span } => {
            assert_eq!(name, "unicod");
            assert_eq!(span.slice(&text), "unicod=\"true\"");
        }
        other => panic!("expected UnknownAnnotation, got {other:?}"),
    }
}

#[test]
fn a_typoed_token_annotation_refuses() {
    let text = r#"
language "tiny" version="1.0.0"

tokens {
    id kind=re "[a-z]+" nod="true"
}
"#;
    let error = load(text).expect_err("the typo refuses");
    match error {
        SurfaceError::UnknownAnnotation { name, span } => {
            assert_eq!(name, "nod");
            assert_eq!(span.slice(text), "nod=\"true\"");
        }
        other => panic!("expected UnknownAnnotation, got {other:?}"),
    }
}

#[test]
fn a_typoed_rule_annotation_refuses() {
    let text = r#"
language "tiny" version="1.0.0"

tokens {
    id kind=re "[a-z]+"
}

grammar {
    doc kind=seq id reues="true"
}
"#;
    let error = load(text).expect_err("the typo refuses");
    match error {
        SurfaceError::UnknownAnnotation { name, span } => {
            assert_eq!(name, "reues");
            assert_eq!(span.slice(text), "reues=\"true\"");
        }
        other => panic!("expected UnknownAnnotation, got {other:?}"),
    }
}

#[test]
fn a_section_node_annotation_refuses() {
    // The `tokens`/`grammar` section nodes read no named entries; one
    // rides in as an unknown annotation the same way.
    let text = r#"
language "tiny" version="1.0.0"

tokens stray="x" {
    id kind=re "[a-z]+"
}
"#;
    let error = load(text).expect_err("the stray key refuses");
    match error {
        SurfaceError::UnknownAnnotation { name, .. } => assert_eq!(name, "stray"),
        other => panic!("expected UnknownAnnotation, got {other:?}"),
    }
}

#[test]
fn the_first_unknown_annotation_in_document_order_wins() {
    // One typo on the `language` node, one on a token: the document
    // walk reports the earlier node's key.
    let text = grammar(" unicode2=\"true\"").replace(
        "id kind=re \"[a-z]+\" node=\"true\"",
        "id kind=re \"[a-z]+\" node2=\"true\"",
    );
    let error = load(&text).expect_err("the first typo refuses");
    match error {
        SurfaceError::UnknownAnnotation { name, .. } => assert_eq!(name, "unicode2"),
        other => panic!("expected UnknownAnnotation, got {other:?}"),
    }
}

#[test]
fn the_refusal_message_names_the_key_and_byte() {
    let text = grammar(" unicod=\"true\"");
    let error = load(&text).expect_err("the typo refuses");
    let message = error.to_string();
    assert!(
        message.contains("unknown annotation `unicod`"),
        "message names the key: {message}"
    );
    assert!(
        message.contains("at byte"),
        "message carries the offset: {message}"
    );
}

#[test]
fn every_declared_annotation_still_loads() {
    // The over-refusal guard: every key the loader reads, on every node
    // type it reads it, still loads — through BOTH entry points (the
    // span-preserving doc and the IR lowering).
    let text = r#"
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
    let doc = load(text).expect("every known key loads");
    assert_eq!(doc.language.dialects, ["lts"]);
    assert!(load_grammar(text).is_ok(), "the IR lowering accepts it too");
}

#[test]
fn the_canonical_round_trip_is_unchanged() {
    // The gate refuses inputs; it never changes what a clean document
    // renders back as.
    let text = grammar("");
    let doc = load(&text).expect("loads");
    let again = load(&render(&doc)).expect("renders and loads again");
    assert_eq!(render(&again), render(&doc));
}

#[test]
fn the_gate_rides_the_ir_path_too() {
    // `load_grammar` (the CLI's entry) goes through `load`, so the gate
    // holds there as well.
    let text = grammar(" nod=\"true\"");
    let error = load_grammar(&text).expect_err("the typo refuses");
    match error {
        SurfaceError::UnknownAnnotation { name, .. } => assert_eq!(name, "nod"),
        other => panic!("expected UnknownAnnotation, got {other:?}"),
    }
}
