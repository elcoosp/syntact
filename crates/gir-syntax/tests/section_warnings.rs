//! The forward-compat section contract on the surface (roadmap §5.1
//! principle 5 TDD: *"Versioned + feature-gated. The IR has a schema
//! version; packages declare `ir_min`/`ir_max`; unknown annotations are
//! errors, unknown sections are warnings (forward-compat)."*).
//!
//! Plan line pinned (§5.1 principle 5, second half): *"unknown sections
//! are warnings (forward-compat)"*. Issue 004's loader refused every
//! top-level node outside `language`/`tokens`/`grammar`
//! ([`SurfaceError::UnknownSection`]) — the opposite of the plan's
//! forward-compat contract: a package authored against a newer schema
//! revision (§5.2's `scanner`/`recovery`/`incremental`/`indexing`
//! sections, shipped by a later compiler) could not load at all. This
//! suite pins the warning: an unknown section is recorded on the
//! document with its span and skipped, the load succeeds, and the
//! annotation gate's half of the same sentence is untouched.
//!
//! Boundary (§5.1 principle 5, first half, deliberately still an
//! error): a typo'd key on a *known* section node is an unknown
//! annotation and refuses, exactly as `annotation_gate.rs` pins it.

use gir_syntax::{SurfaceError, SurfaceWarning, load, load_grammar_with_warnings, render};

/// The body of a minimal grammar (one token, one rule over it).
const BODY: &str = r#"

tokens {
    id kind=re "[a-z]+" node="true"
}

grammar {
    doc kind=seq id
}
"#;

/// A whole grammar document with one unknown top-level section.
fn grammar_with(section: &str) -> String {
    format!("language \"tiny\" version=\"1.0.0\" extension=\"tiny\"\n{section}{BODY}")
}

#[test]
fn an_unknown_section_loads_with_a_recorded_warning() {
    // §5.2's `recovery` block rides in from a future compiler: the load
    // succeeds, the section is skipped, and the warning names it.
    let text = grammar_with("recovery {\n    value sync=\"]\"\n}\n");
    let doc = load(&text).expect("the forward-compat package loads");
    assert_eq!(doc.warnings.len(), 1, "{:?}", doc.warnings);
    // The enum has one variant today; a match keeps the destructure
    // robust if the warning set ever grows.
    let SurfaceWarning::UnknownSection { name, span } = &doc.warnings[0];
    assert_eq!(name, "recovery");
    assert_eq!(span.slice(&text), "recovery {\n    value sync=\"]\"\n}");
    // The consumed sections are intact beside the skipped one.
    assert_eq!(doc.tokens.len(), 1);
    assert_eq!(doc.rules.len(), 1);
}

#[test]
fn every_planned_section_name_warns_and_skips() {
    // One package that declares all the §5.2 sections the loader does
    // not model yet: each is recorded, none aborts the walk.
    let text = grammar_with(
        "manifest {\n    profile opt-level=\"2\"\n}\n\
         scanner {\n    modes stack=\"normal\"\n}\n\
         recovery {\n    value sync=\"]\"\n}\n\
         incremental {\n    reuse margin=25\n}\n\
         indexing {\n    scope enable=\"true\"\n}\n\
         queries {\n    symbols pattern=\"(doc (id) @n)\"\n}\n",
    );
    let doc = load(&text).expect("the package loads");
    let names: Vec<&str> = doc
        .warnings
        .iter()
        .map(|warning| match warning {
            SurfaceWarning::UnknownSection { name, .. } => name.as_str(),
        })
        .collect();
    assert_eq!(
        names,
        [
            "manifest",
            "scanner",
            "recovery",
            "incremental",
            "indexing",
            "queries"
        ]
    );
}

#[test]
fn the_warning_message_names_the_section_and_the_skip() {
    let text = grammar_with("recovery {\n    value sync=\"]\"\n}\n");
    let doc = load(&text).expect("loads");
    let message = doc.warnings[0].to_string();
    assert!(
        message.contains("unknown section `recovery`"),
        "message names the section: {message}"
    );
    assert!(
        message.contains("at byte"),
        "message carries the offset: {message}"
    );
    assert!(
        message.contains("skipped"),
        "message says the section was skipped, not refused: {message}"
    );
}

#[test]
fn a_clean_document_carries_no_warnings() {
    let doc = load(&grammar_with("")).expect("loads");
    assert!(doc.warnings.is_empty(), "{:?}", doc.warnings);
}

#[test]
fn a_typoed_key_on_a_known_section_still_refuses() {
    // The sentence's two halves meet here: `tokens` is known, so its
    // annotations go through the gate (errors); `recovery` is unknown,
    // so it warns and skips wholesale — the loader does not pretend to
    // read a future section's keys.
    let known = r#"
language "tiny" version="1.0.0"

tokens stray="x" {
    id kind=re "[a-z]+"
}
"#;
    let error = load(known).expect_err("the annotation gate still holds");
    assert!(
        matches!(error, SurfaceError::UnknownAnnotation { ref name, .. } if name == "stray"),
        "{error:?}"
    );

    let unknown = r#"
language "tiny" version="1.0.0"

recovery stray="x" {
    value sync="]"
}
"#;
    let doc = load(unknown).expect("the future section loads");
    assert_eq!(doc.warnings.len(), 1, "{:?}", doc.warnings);
}

#[test]
fn the_warning_rides_the_ir_path_too() {
    // `load_grammar_with_warnings` (the CLI's new entry) surfaces the
    // same record the span-preserving doc carries.
    let text = grammar_with("recovery {\n    value sync=\"]\"\n}\n");
    let (grammar, warnings) = load_grammar_with_warnings(&text).expect("the package lowers");
    assert_eq!(grammar.name, "tiny");
    assert_eq!(warnings.len(), 1);
    assert!(matches!(
        &warnings[0],
        SurfaceWarning::UnknownSection { name, .. } if name == "recovery"
    ));
}

#[test]
fn the_round_trip_drops_skipped_sections_and_says_so() {
    // `render` emits what the loader consumed; the skipped section is
    // gone from the rendered text, and re-loading the render carries no
    // warning for it (there is nothing left to skip).
    let text = grammar_with("recovery {\n    value sync=\"]\"\n}\n");
    let doc = load(&text).expect("loads");
    let rendered = render(&doc);
    assert!(!rendered.contains("recovery"), "{rendered}");
    let again = load(&rendered).expect("reloads");
    assert!(again.warnings.is_empty(), "{:?}", again.warnings);
    assert_eq!(render(&again), rendered);
}
