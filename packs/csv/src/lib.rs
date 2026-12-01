//! # packs-csv — community CSV pack (issue 040)
//!
//! Reference CSV (RFC 4180 subset) parser on the runtime-core event
//! protocol, at the flagship TDD bar: comma-separated rows, quoted
//! fields with `""` escapes (which may span lines and contain commas),
//! empty fields, and newline-terminated rows.
//!
//! The pack also ships the repo's first lex-mode facet
//! ([`modes`]): a `lexgen::ModeLexer` over the declared csv/quoted
//! modes, the §9.3 "lexer mode stack" pane's data — a view gated to
//! agree with the reference's `QUOTED` token ranges, never a second
//! parser.
//!
//! Kind numbering (mirroring the other packs):
//! - node kinds: [`kinds`], tokens: [`token_kinds`] (dense continuation),
//! - offending regions: [`runtime_core::ERROR_KIND`] nodes and tokens,
//! - implicit root: [`ROOT_KIND`].
//!
//! # Trivia discipline (ADR-008)
//!
//! CSV has no comments; the only trivia is stray whitespace *between*
//! tokens (e.g. `"a" , b`). Newlines are **structural tokens** (row
//! terminators), never trivia. Tokens + trivia partition `[0, len)` so
//! `render(parse(x)) == x` byte-for-byte.

pub mod modes;
pub mod reference;

/// Node kinds for the CSV grammar (dense).
pub mod kinds {
    /// One output record: fields separated by commas.
    pub const ROW: u16 = 0;
    /// One field: quoted or bare.
    pub const FIELD: u16 = 1;

    /// The grammar's node-kind names in query spelling (lowercase
    /// kebab), in id order — the canonical name↔id table the
    /// registry's kind-name facet serves (§7.8's kind validation,
    /// §9.3's query matcher; the `kinds` module's node space, the
    /// established resolver name space — ids strictly ascending).
    pub const KIND_NAMES: &[(&str, u16)] = &[("row", ROW), ("field", FIELD)];
}

/// Token kinds — dense continuation of [`kinds`].
pub mod token_kinds {
    /// `,`
    pub const COMMA: u16 = 2;
    /// A `"…"` field (with `""` escapes; may span lines).
    pub const QUOTED: u16 = 3;
    /// A raw run to the next `,`/newline (may be zero-width).
    pub const BARE: u16 = 4;
    /// `\n` or `\r\n` — the row terminator (structural).
    pub const NEWLINE: u16 = 5;
    /// Stray whitespace between tokens: never a token event (ADR-008).
    pub const WHITESPACE: u16 = 6;
}

/// Implicit document-root kind for the green tree — pack-local sentinel,
/// numbered below the runtime-core sentinels so the pack's dense
/// `0..=6` ids stay collision-free.
pub const ROOT_KIND: u16 = u16::MAX - 5;

/// Parse CSV source into a green tree (the full integration:
/// `parse_events` → `process` → `drive_sink` → `TreeBuilder`).
///
/// # Errors
/// Structural errors (a malformed event stream) propagate as `Err`;
/// malformed *CSV* is recovered, not an error.
pub fn parse(source: &str) -> Result<std::sync::Arc<runtime_core::tree::GreenNode>, String> {
    reference::parse(source)
}

/// The pack's [`Language`](runtime_core::language::Language) identity
/// (roadmap §8's "traits (runtime-core)" sketch block): the trait face of
/// this pack — the same lossless parse behind the typed seam, tagged with
/// the runtime ABI it was built against.
pub struct Csv;

impl runtime_core::language::Language for Csv {
    const NAME: &'static str = "csv";
    const ABI: runtime_core::language::AbiTag = runtime_core::language::AbiTag::RUNTIME;
    type Green = std::sync::Arc<runtime_core::tree::GreenNode>;

    fn parse(source: &str) -> Result<Self::Green, runtime_core::query::ParseFailure> {
        crate::parse(source).map_err(runtime_core::query::ParseFailure::from)
    }
}

/// §9.5's compile-time check ("pin `runtime-core` by semver + `AbiTag`
/// (compile-time check)"): a pack tagged with a foreign ABI tag refuses
/// to compile.
const _: () = <Csv as runtime_core::language::Pinned>::PIN;

#[cfg(test)]
mod tests;
