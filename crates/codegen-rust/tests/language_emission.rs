//! The `Language` trait impl in the emitted crate (roadmap §4.3's
//! generated-crate anatomy, `lib.rs` row: *"Language trait impl,
//! version/ABI tags"* — the codegen half of the §8 trait sketch and
//! §9.5's contract).
//!
//! Plan pins (docs/architecture-and-roadmap.md):
//!
//! - §4.3 "Generated crate anatomy": the emitted `lib.rs` carries the
//!   pack identity as a [`Language`]
//!   impl — `NAME` is the grammar's name, `ABI` is the runtime tag the
//!   crate was generated against, and the §9.5 compile-time pin
//!   (`const _: () = <… as Pinned>::PIN;`) refuses to compile the crate
//!   against a foreign runtime ABI;
//! - §9.5 "Versioning & stability": *"Generated crates pin
//!   `runtime-core` by semver + `AbiTag` (compile-time check)."* — the
//!   emitted crate carries the grammar version and the ABI tag as
//!   public constants so a consumer can assert the pairing without
//!   parsing the banner.

use codegen_rust::emit_crate;
use descent_lower::lower;
use gir_syntax::load_grammar;
use lexgen::compile as lex_compile;

/// A minimal fixture grammar (one alt of two token rules).
const GRAMMAR: &str = r#"
language "tiny" version="2.3.4" extension="tiny"

tokens {
    id kind=re "[a-z]+" node="true"
    ws kind=re "[ \t\r\n]+" trivia="true"
}

grammar {
    doc  node="true" kind=seq id
}
"#;

/// The emitted `src/lib.rs` for the fixture.
fn lib_source() -> String {
    let grammar = load_grammar(GRAMMAR).expect("fixture loads");
    let lowered = lower(&grammar).expect("fixture lowers");
    let scanner = lex_compile(&grammar).expect("fixture lexes");
    let emitted = emit_crate(&lowered, &scanner, "tiny", "2.3.4").expect("emits");
    emitted
        .file("src/lib.rs")
        .expect("lib module emitted")
        .to_owned()
}

#[test]
fn the_emitted_lib_carries_the_language_impl() {
    let lib = lib_source();
    assert!(
        lib.contains("impl runtime_core::language::Language for Grammar {"),
        "the §4.3 Language impl is emitted:\n{lib}"
    );
    assert!(
        lib.contains("const NAME: &'static str = GRAMMAR_NAME;"),
        "NAME is the grammar's name (the GRAMMAR_NAME tag):\n{lib}"
    );
    assert!(
        lib.contains("    const ABI: runtime_core::language::AbiTag = RUNTIME_ABI;\n"),
        "ABI is the runtime tag the crate was generated against:\n{lib}"
    );
    assert!(
        lib.contains("type Green = std::sync::Arc<runtime_core::tree::GreenNode>;"),
        "Green is the shipped green-tree shape:\n{lib}"
    );
}

#[test]
fn the_emitted_lib_carries_the_version_and_abi_tags() {
    let lib = lib_source();
    assert!(
        lib.contains("pub const GRAMMAR_NAME: &str = \"tiny\";"),
        "the grammar name is a public tag:\n{lib}"
    );
    assert!(
        lib.contains("pub const GRAMMAR_VERSION: &str = \"2.3.4\";"),
        "the grammar version is a public tag:\n{lib}"
    );
    assert!(
        lib.contains("pub const RUNTIME_ABI: runtime_core::language::AbiTag = runtime_core::language::AbiTag::RUNTIME;"),
        "the runtime ABI tag is a public constant:\n{lib}"
    );
}

#[test]
fn the_emitted_lib_carries_the_compile_time_abi_pin() {
    let lib = lib_source();
    assert!(
        lib.contains("const _: () = <Grammar as runtime_core::language::Pinned>::PIN;"),
        "the §9.5 compile-time pin rides the emitted crate:\n{lib}"
    );
}

#[test]
fn the_emitted_parse_delegates_through_the_trait_consistently() {
    let lib = lib_source();
    assert!(
        lib.contains(
            "fn parse(source: &str) -> Result<Self::Green, runtime_core::query::ParseFailure>"
        ),
        "the trait parse keeps the structural Err contract:\n{lib}"
    );
    assert!(
        lib.contains("crate::parse(source).map_err(runtime_core::query::ParseFailure::from)"),
        "the trait parse delegates to this crate's own `parse`:\n{lib}"
    );
}
