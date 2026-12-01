//! # packs-ini — community INI pack (issue 040)
//!
//! Reference INI parser on the runtime-core event protocol, at the
//! flagship TDD bar: `[section]` headers, `key = value` settings, `;`
//! and `#` comments as trivia, blank lines as whitespace trivia.
//!
//! Kind numbering (mirroring the other packs):
//! - node kinds: [`kinds`], tokens: [`token_kinds`] (dense continuation),
//! - offending regions: [`runtime_core::ERROR_KIND`] nodes and tokens,
//! - implicit root: [`ROOT_KIND`].
//!
//! # Trivia discipline (ADR-008)
//!
//! Whitespace (including the newlines that terminate lines) and
//! comments are never token events — they ride
//! `runtime_core::sink::TriviaRecord`s attached at tree-build time, so
//! `render(parse(x)) == x` byte-for-byte.

pub mod reference;

/// Node kinds for the INI grammar (dense).
pub mod kinds {
    /// `[section]` header.
    pub const SECTION: u16 = 0;
    /// `key = value` entry (the value may be absent).
    pub const SETTING: u16 = 1;

    /// The grammar's node-kind names in query spelling (lowercase
    /// kebab), in id order — the canonical name↔id table the
    /// registry's kind-name facet serves (§7.8's kind validation,
    /// §9.3's query matcher; the `kinds` module's node space, the
    /// established resolver name space — ids strictly ascending).
    pub const KIND_NAMES: &[(&str, u16)] = &[("section", SECTION), ("setting", SETTING)];
}

/// Token kinds — dense continuation of [`kinds`].
pub mod token_kinds {
    /// `[`
    pub const LBRACKET: u16 = 2;
    /// `]`
    pub const RBRACKET: u16 = 3;
    /// `=`
    pub const EQUALS: u16 = 4;
    /// A section name or setting key (raw run, untrimmed).
    pub const BARE: u16 = 5;
    /// A setting value (raw run to end of line, may be empty).
    pub const VALUE: u16 = 6;
    /// Whitespace trivia: never a token event (ADR-008).
    pub const WHITESPACE: u16 = 7;
    /// `; …` / `# …` comment trivia: never a token event (ADR-008).
    pub const COMMENT: u16 = 8;
}

/// Implicit document-root kind for the green tree — pack-local sentinel,
/// numbered below the runtime-core sentinels so the pack's dense
/// `0..=8` ids stay collision-free.
pub const ROOT_KIND: u16 = u16::MAX - 5;

/// Parse INI source into a green tree (the full integration:
/// `parse_events` → `process` → `drive_sink` → `TreeBuilder`).
///
/// # Errors
/// Structural errors (a malformed event stream) propagate as `Err`;
/// malformed *INI* is recovered, not an error.
pub fn parse(source: &str) -> Result<std::sync::Arc<runtime_core::tree::GreenNode>, String> {
    reference::parse(source)
}

/// The pack's [`Language`](runtime_core::language::Language) identity
/// (roadmap §8's "traits (runtime-core)" sketch block): the trait face of
/// this pack — the same lossless parse behind the typed seam, tagged with
/// the runtime ABI it was built against.
pub struct Ini;

impl runtime_core::language::Language for Ini {
    const NAME: &'static str = "ini";
    const ABI: runtime_core::language::AbiTag = runtime_core::language::AbiTag::RUNTIME;
    type Green = std::sync::Arc<runtime_core::tree::GreenNode>;

    fn parse(source: &str) -> Result<Self::Green, runtime_core::query::ParseFailure> {
        crate::parse(source).map_err(runtime_core::query::ParseFailure::from)
    }
}

/// §9.5's compile-time check ("pin `runtime-core` by semver + `AbiTag`
/// (compile-time check)"): a pack tagged with a foreign ABI tag refuses
/// to compile.
const _: () = <Ini as runtime_core::language::Pinned>::PIN;

#[cfg(test)]
mod tests;
