//! The pack's declared lexer modes (roadmap §5.2's `scanner.kdl` and
//! §7.3's "mode stack", on the [`lexgen::ModeLexer`] engine — issue
//! 022): base CSV plus the quoted-field mode. The `"` token **pushes**
//! the quoted mode (its `""` escape stays, its closing `"` **pops**),
//! so a quoted field — RFC 4180 line-spanning quotes included — is a
//! mode-stack run, table rows rather than scanner code paths.
//!
//! This is the lex-mode facet the §9.3 "lexer mode stack" pane renders:
//! [`mode_spans`] runs the mode lexer over a source and returns the
//! `(range, mode, depth)` timeline. It is a *view*, not the parse: the
//! lossless reference parser ([`crate::reference`]) stays the
//! conformance surface, and the facet's quoted runs are gated in
//! the crate's tests to agree with the reference's `QUOTED` token ranges
//! byte for byte (one contract, two engines).

use std::ops::Range;
use std::sync::OnceLock;

use lexgen::{ModeAction, ModeLexer, ModeSpec, ModeToken, TokenPattern};

/// The pack's mode names in id order (the pane's stack labels): base
/// CSV, then the quoted-field mode the `"` token pushes.
pub const MODE_NAMES: &[&str] = &["csv", "quoted"];

/// The declared mode table: [`MODE_NAMES`] in id order, each mode's
/// tokens in tie-break priority (the `""` escape before the closing
/// quote — equal-length ties fall to declaration order).
fn specs() -> &'static [ModeSpec] {
    fn lit(text: &str, kind: u16, action: ModeAction) -> ModeToken {
        ModeToken {
            kind,
            pattern: TokenPattern::Lit {
                text: text.to_owned(),
            },
            trivia: false,
            action,
        }
    }
    fn re(pattern: &str, kind: u16, action: ModeAction, trivia: bool) -> ModeToken {
        ModeToken {
            kind,
            pattern: TokenPattern::Re {
                regex: pattern.to_owned(),
            },
            trivia,
            action,
        }
    }
    static SPECS: OnceLock<Vec<ModeSpec>> = OnceLock::new();
    SPECS.get_or_init(|| {
        vec![
            // Mode 0 "csv": fields, separators, and row terminators; the
            // opening quote enters the quoted mode.
            ModeSpec {
                tokens: vec![
                    lit("\"", 0, ModeAction::Push(1)),
                    lit("\r\n", 1, ModeAction::Stay),
                    lit("\n", 2, ModeAction::Stay),
                    lit(",", 3, ModeAction::Stay),
                    re("[^\",\r\n]+", 4, ModeAction::Stay, false),
                    re("[ \t]+", 5, ModeAction::Stay, true),
                ],
            },
            // Mode 1 "quoted": the `""` escape stays, the lone closing
            // quote pops, everything between is content (quotes may
            // span lines, so no newline token here).
            ModeSpec {
                tokens: vec![
                    lit("\"\"", 6, ModeAction::Stay),
                    lit("\"", 7, ModeAction::Pop),
                    re("[^\"]+", 8, ModeAction::Stay, false),
                ],
            },
        ]
    })
}

/// A compiled mode lexer (the stack reset per clone — [`mode_spans`]
/// clones the pristine instance so concurrent requests never share
/// stack state).
fn lexer() -> &'static ModeLexer {
    static LEXER: OnceLock<ModeLexer> = OnceLock::new();
    // Never panics for the shipped table: [`specs`] compiles by
    // construction (every pattern is a literal or a supported class
    // regex, no mode is empty — a programming error in this file, not
    // input-dependent).
    LEXER.get_or_init(|| ModeLexer::new(specs()).expect("the CSV mode table compiles"))
}

/// One timeline row in the registry facet's structural shape (the
/// `kind_names` posture — plain tuples, the pack never depends on the
/// registry): `(byte range, mode id, stack depth)`.
pub type ModeSpanRow = (Range<u32>, u16, usize);

/// Run the mode lexer over `source` and return the §9.3 pane's
/// timeline: every maximal byte run scanned in one `(mode, depth)`
/// stack state, in scan order — the spans partition `[0, len)`. An
/// unterminated quote stays in the pushed mode to EOF (RFC 4180 quotes
/// span lines; the reference parser takes the same boundary for its
/// error region).
///
/// # Panics
/// Never for the shipped mode table (see the private `lexer`); the expect fires
/// only if the static spec failed to compile.
#[must_use]
pub fn mode_spans(source: &str) -> Vec<ModeSpanRow> {
    let mut lexer = lexer().clone();
    lexer
        .scan_traced(source)
        .spans
        .into_iter()
        .map(|span| (span.range, span.mode, span.depth))
        .collect()
}
