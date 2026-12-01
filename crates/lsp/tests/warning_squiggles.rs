//! The grammar LSP's warning squiggles (TDD): the §5.1 forward-compat
//! load warnings surface as editor diagnostics.
//!
//! Pins the follow-up the section-warnings change named
//! (CHANGELOG, "The forward-compat section contract"):
//! *"(warning-squiggles are a follow-up)"*. The loader already records
//! `SurfaceWarning::UnknownSection { name, span }` on the document
//! (`GirDoc::warnings`, §5.1 principle 5's *"unknown sections are
//! warnings"* half); the LSP's document model loaded through the
//! warning-blind entry (`gir_syntax::load` reads the same `GirDoc`
//! but the analysis dropped its warnings on the floor), so an editor
//! showed a forward-compat package as perfectly clean while the CLI
//! printed the warning. The squiggle closes that gap: severity 2
//! (Warning) at the skipped section's span, message shaped like the
//! CLI's ("unknown section `recovery` … skipped"), errors unchanged.

use lsp::analysis::{DiagSeverity, Document};

/// A grammar whose `recovery` section is a newer-schema revision the
/// loader does not model (§5.2's forward-compat section set).
const FORWARD_COMPAT: &str = "\
language \"mini\" version=\"1.0.0\" extension=\"mini\"

tokens {
    number kind=re \"[0-9]+\"
}

grammar {
    expr kind=seq number
}

recovery {
    expr sync=\"]\"
}
";

#[test]
fn an_unknown_section_squiggles_as_a_warning() {
    let doc = Document::open(FORWARD_COMPAT.to_owned());
    let warnings: Vec<_> = doc
        .diagnostics
        .iter()
        .filter(|diag| diag.severity == DiagSeverity::Warning)
        .collect();
    assert_eq!(
        warnings.len(),
        1,
        "one warning squiggle for the one skipped section: {:?}",
        doc.diagnostics
    );
    let warning = warnings[0];
    assert!(
        warning.message.contains("unknown section"),
        "the message names the refusal class: {}",
        warning.message
    );
    assert!(
        warning.message.contains("recovery"),
        "the message names the skipped section: {}",
        warning.message
    );
    assert!(
        warning.message.contains("skipped"),
        "the message says what happened to it: {}",
        warning.message
    );
    // The squiggle sits on the section's own span, not at (0,0).
    assert!(
        warning.range.start.line > 0,
        "the `recovery` section starts below the header: {:?}",
        warning.range
    );
}

#[test]
fn a_clean_document_carries_no_warning_squiggles() {
    let doc = Document::open(
        "language \"mini\" version=\"1.0.0\" extension=\"mini\"\n\n\
         tokens {\n    number kind=re \"[0-9]+\"\n}\n\n\
         grammar {\n    expr kind=seq number\n}\n"
            .to_owned(),
    );
    assert!(
        doc.diagnostics
            .iter()
            .all(|diag| diag.severity != DiagSeverity::Warning),
        "a clean grammar warns about nothing: {:?}",
        doc.diagnostics
    );
}

#[test]
fn error_diagnostics_keep_their_severity() {
    // A typo'd annotation key on a KNOWN section still refuses (the
    // annotation gate's half of §5.1 principle 5) — an error, never
    // downgraded to the warning class the unknown-SECTION half uses.
    let doc = Document::open(
        "language \"mini\" version=\"1.0.0\" extension=\"mini\"\n\n\
         tokens {\n    number kind=re \"[0-9]+\" nod=\"true\"\n}\n\n\
         grammar {\n    expr kind=seq number\n}\n"
            .to_owned(),
    );
    assert!(
        doc.diagnostics
            .iter()
            .any(|diag| diag.severity == DiagSeverity::Error),
        "the unknown annotation stays an error: {:?}",
        doc.diagnostics
    );
}
