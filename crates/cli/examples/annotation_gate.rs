//! Example: the unknown-annotation gate — roadmap §5.1 principle 5's
//! *"Versioned + feature-gated. … unknown annotations are errors,
//! unknown sections are warnings (forward-compat)"*, annotation half.
//!
//! The loader refused unknown sections and unknown kinds from issue 004
//! on, but a misspelled annotation KEY (`nod="true"` for `node="true"`)
//! matched no handler and was silently dropped — the load succeeded and
//! the annotation never reached the IR. The gate closes that hole: every
//! named entry on a `language` node, a token entry, a rule entry, or a
//! section node must be a key the loader reads, or the load refuses with
//! [`gir_syntax::SurfaceError::UnknownAnnotation`] at the entry's span —
//! the compiler never silently skips an annotation, the repo's
//! named-refusal convention applied to the surface's own keys.
//!
//! This example drives the gate the way a grammar author meets it: one
//! typo'd document (the refusal, with the span sliced out of the source),
//! then the corrected document loading clean.
//!
//! Run: `cargo run -p cli --example annotation_gate`

use gir_syntax::{SurfaceError, load};

/// The typo'd document: `reues="true"` where the author meant
/// `reuse="true"`.
const TYPO: &str = r#"
language "notes" version="1.0.0" extension="notes"

tokens {
    word kind=re "[a-z]+" node="true"
    ws   kind=re "[ \t\r\n]+" trivia="true"
}

grammar {
    doc kind=seq word ws word reues="true"
}
"#;

/// The corrected document.
const CLEAN: &str = r#"
language "notes" version="1.0.0" extension="notes"

tokens {
    word kind=re "[a-z]+" node="true"
    ws   kind=re "[ \t\r\n]+" trivia="true"
}

grammar {
    doc kind=seq word ws word reuse="true"
}
"#;

fn main() {
    match load(TYPO) {
        Err(SurfaceError::UnknownAnnotation { name, span }) => {
            let sliced = span.slice(TYPO);
            println!("refused: unknown annotation `{name}`");
            println!("  at byte {}: `{sliced}`", span.start);
            println!("  the loader reads no such key — the load stops here");
        }
        Err(other) => panic!("unexpected refusal: {other}"),
        Ok(_) => panic!("the typo'd document must refuse"),
    }

    let doc = load(CLEAN).expect("the corrected document loads");
    println!(
        "clean: {} token(s), {} rule(s)",
        doc.tokens.len(),
        doc.rules.len()
    );
    println!(
        "the annotation reached the surface: doc.reuse = {}",
        doc.rules[0].reuse
    );
}
