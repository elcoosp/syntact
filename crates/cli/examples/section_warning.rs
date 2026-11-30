//! Example: the forward-compat section contract — roadmap §5.1
//! principle 5's *"Versioned + feature-gated. … unknown annotations are
//! errors, unknown sections are warnings (forward-compat)"*, section
//! half.
//!
//! Issue 004's loader refused every top-level node outside
//! `language`/`tokens`/`grammar`, so a package authored against a newer
//! schema revision — §5.2's `manifest`/`scanner`/`recovery`/
//! `incremental`/`indexing`/`queries` sections, consumed by a later
//! compiler — could not load at all. The contract flips that half of
//! the sentence: an unknown section is spanned, recorded on
//! [`gir_syntax::GirDoc::warnings`], and skipped. The load succeeds,
//! the walk never interprets a future section's body (no annotation
//! gate runs inside it), and the CLI prints every record on stderr
//! before the verdict — the compiler never silently skips a section it
//! does not model.
//!
//! This example drives the contract the way a grammar author meets it:
//! one package that declares two future sections (the load succeeds
//! with the warnings named and sliced), then the same package's clean
//! core loading without a single warning.
//!
//! Run: `cargo run -p cli --example section_warning`

use gir_syntax::{SurfaceWarning, load};

/// The forward-compat package: today's three sections plus two §5.2
/// sections from a future compiler.
const PACKAGE: &str = r#"
language "notes" version="1.0.0" extension="notes"

manifest {
    profile opt-level="2"
}
recovery {
    doc sync=";"
}

tokens {
    word kind=re "[a-z]+" node="true"
    ws   kind=re "[ \t\r\n]+" trivia="true"
}

grammar {
    doc kind=seq word ws
}
"#;

/// The same package without the future sections.
const CLEAN: &str = r#"
language "notes" version="1.0.0" extension="notes"

tokens {
    word kind=re "[a-z]+" node="true"
    ws   kind=re "[ \t\r\n]+" trivia="true"
}

grammar {
    doc kind=seq word ws
}
"#;

fn main() {
    let doc = load(PACKAGE).expect("the forward-compat package loads");
    println!(
        "loaded: {} token(s), {} rule(s), {} warning(s)",
        doc.tokens.len(),
        doc.rules.len(),
        doc.warnings.len()
    );
    for warning in &doc.warnings {
        match warning {
            SurfaceWarning::UnknownSection { name, span } => {
                let sliced = span.slice(PACKAGE);
                let head = sliced.lines().next().expect("non-empty section");
                println!("warning: unknown section `{name}` — skipped (§5.1 forward-compat)");
                println!("  at byte {}: `{head}`", span.start);
            }
        }
    }
    println!("the skipped sections never reached the IR; today's sections did");

    let clean = load(CLEAN).expect("the clean package loads");
    println!(
        "clean: {} token(s), {} rule(s), {} warning(s)",
        clean.tokens.len(),
        clean.rules.len(),
        clean.warnings.len()
    );
}
