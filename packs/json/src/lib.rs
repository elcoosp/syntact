//! # packs-json — the JSON grammar pack (roadmap §12.4, P0 gate)
//!
//! End-to-end reference pack: the hand-written **reference parser** on the
//! event protocol (the differential oracle — the hand-written parser
//! precedes codegen so generation chases a known-good shape).
//!
//! P0 exit gate (roadmap §12.3): JSON pack parses the official JSON test
//! suite subset; byte-faithful on corpus; fuzz-clean on losslessness.

pub mod reference;
pub mod typed;

/// Node kinds for the JSON grammar (dense, mirrors grammar.kdl ordering).
pub mod kinds {
    // Missing-docs is satisfied by the enum-like const doc lines below;
    // each constant carries its own doc comment.

    /// `object`
    pub const OBJECT: u16 = 0;
    /// `array`
    pub const ARRAY: u16 = 1;
    /// `pair` (name : value)
    pub const PAIR: u16 = 2;
    /// `string` (both object keys and string values)
    pub const STRING: u16 = 3;
    /// `number`
    pub const NUMBER: u16 = 4;
    /// `true`
    pub const TRUE: u16 = 5;
    /// `false`
    pub const FALSE: u16 = 6;
    /// `null`
    pub const NULL: u16 = 7;

    /// The grammar's node-kind names in query spelling (lowercase
    /// kebab), in id order — the canonical name↔id table the
    /// registry's kind-name facet serves (§7.8's kind validation,
    /// §9.3's query matcher; the `kinds` module's node space, the
    /// established resolver name space — ids strictly ascending).
    pub const KIND_NAMES: &[(&str, u16)] = &[
        ("object", OBJECT),
        ("array", ARRAY),
        ("pair", PAIR),
        ("string", STRING),
        ("number", NUMBER),
        ("true", TRUE),
        ("false", FALSE),
        ("null", NULL),
    ];
}

/// Parse JSON with the reference parser, returning the green tree
/// (implemented in issue 019). The diagnostic side table stays
/// internal to the reference parser; hosts that need the messages
/// resolve the event stream's deferred diag indexes themselves —
/// [`runtime_core::sink::DiagCollector`] is the built-in resolver.
///
/// # Errors
/// Never fails structurally; malformed input produces ERROR events and a
/// non-zero error count (error recovery keeps the result lossless).
pub fn parse(source: &str) -> Result<std::sync::Arc<runtime_core::tree::GreenNode>, String> {
    reference::parse(source)
}

/// The pack's [`Language`](runtime_core::language::Language) identity
/// (roadmap §8's "traits (runtime-core)" sketch block): the trait face of
/// this pack — the same lossless parse behind the typed seam, tagged with
/// the runtime ABI it was built against.
pub struct Json;

impl runtime_core::language::Language for Json {
    const NAME: &'static str = "json";
    const ABI: runtime_core::language::AbiTag = runtime_core::language::AbiTag::RUNTIME;
    type Green = std::sync::Arc<runtime_core::tree::GreenNode>;

    fn parse(source: &str) -> Result<Self::Green, runtime_core::query::ParseFailure> {
        crate::parse(source).map_err(runtime_core::query::ParseFailure::from)
    }
}

/// §9.5's compile-time check ("pin `runtime-core` by semver + `AbiTag`
/// (compile-time check)"): a pack tagged with a foreign ABI tag refuses
/// to compile.
const _: () = <Json as runtime_core::language::Pinned>::PIN;

#[cfg(test)]
mod tests;
