//! The §8 `Language` trait + the §9.5 `AbiTag` compatibility contract —
//! the reconciliation table's *missing* verdict on the roadmap's public
//! API sketch, pinned end-to-end here.
//!
//! Plan pins (docs/architecture-and-roadmap.md):
//!
//! - §8 "Public API sketch", the "---- traits (runtime-core) ----" block:
//!   *"pub trait Language: Send + Sync { const NAME: &'static str; const
//!   ABI: `AbiTag`; … /* codegen/runtime compat contract */ type `Green`; …
//!   }"*. The `parse` shape is this codebase's shipped pack entry
//!   (`fn(&str) -> Result<Arc<GreenNode>, String>`, the structural
//!   `ParseFn` every consumer already drives) — the sketch's allocator /
//!   `ParseMode` signature predates the 1.0 freeze and the sink/mode
//!   design that replaced it.
//! - §9.5 "Versioning & stability": *"Generated crates pin
//!   `runtime-core` by semver + `AbiTag` (compile-time check)."* — pinned
//!   here as the pack-side `const _: () = <Pack as Pinned>::PIN;` assert
//!   (a `Language` impl tagged with a foreign `AbiTag` refuses to
//!   compile), and in emitted crates by codegen
//!   (`codegen-rust/tests/language_emission.rs` pins the emitted impl and
//!   its pin).
//! - §4.3 "Generated crate anatomy", the `lib.rs` row: *"Language trait
//!   impl, version/ABI tags."*
//!
//! What each gate proves:
//!
//! - the trait face and the structural face are the same parse (the
//!   bridge is the pack's own fn, not a second engine);
//! - generic consumers drive the trait (the §8 sketch's point: hosts
//!   code against `L: Language`, not against one pack);
//! - the `Err` side stays structural (`ParseFailure`), and the bridge
//!   keeps the packs' `String` contract;
//! - `AbiTag` equality is the compatibility relation, and a mismatched
//!   tag cannot pass the pin.

use std::sync::Arc;

use runtime_core::language::{AbiTag, Language, Pinned, parse_fn};
use runtime_core::query::ParseFailure;
use runtime_core::tree::GreenNode;

/// The trait face of the JSON pack: the canonical impl shape every pack
/// and emitted crate carries (§4.3's `lib.rs` row).
struct JsonPack;

impl Language for JsonPack {
    const NAME: &'static str = "json";
    const ABI: AbiTag = AbiTag::RUNTIME;
    type Green = Arc<GreenNode>;

    fn parse(source: &str) -> Result<Self::Green, ParseFailure> {
        packs_json::parse(source).map_err(ParseFailure::from)
    }
}

// §9.5's compile-time check, pack-side: a `Language` impl whose `ABI`
// differs from the runtime tag fails the build right here.
const _: () = <JsonPack as Pinned>::PIN;

/// A pack whose structural side rejects input outright (the `Err` path
/// the lossless packs never take — the bridge must keep it typed).
struct RejectingPack;

impl Language for RejectingPack {
    const NAME: &'static str = "rejecting";
    const ABI: AbiTag = AbiTag::RUNTIME;
    type Green = Arc<GreenNode>;

    fn parse(source: &str) -> Result<Self::Green, ParseFailure> {
        if source.is_empty() {
            Err(ParseFailure::from("empty input rejected".to_owned()))
        } else {
            Ok(packs_json::parse(source).expect("json parses losslessly"))
        }
    }
}

const _: () = <RejectingPack as Pinned>::PIN;

/// A generic consumer (the §8 sketch's point): hosts code against
/// `L: Language` and reach the structural seam through it.
fn parse_through<L>(source: &str) -> Result<Arc<GreenNode>, String>
where
    L: Language<Green = Arc<GreenNode>>,
{
    parse_fn::<L>()(source)
}

#[test]
fn trait_face_matches_the_structural_entry() {
    let source = r#"{"name": "syntact", "n": 42}"#;
    let through_trait = <JsonPack as Language>::parse(source).expect("json parses");
    let direct = packs_json::parse(source).expect("json parses");
    assert_eq!(
        through_trait, direct,
        "the trait delegates to the pack's own entry"
    );
}

#[test]
fn the_bridge_hands_the_pack_fn_to_the_structural_seam() {
    let source = r#"{"a": [1, 2]}"#;
    let entry = parse_fn::<JsonPack>();
    let tree = entry(source).expect("json parses");
    assert_eq!(
        tree.text_len,
        u32::try_from(source.len()).expect("small doc")
    );
    assert!(!tree.has_error, "well-formed input carries no ERROR region");
    // The registry's `ParseFn` shape is exactly this signature — the
    // bridge is drop-in for `pack_registry::PackEntry`.
    let entries: Vec<fn(&str) -> Result<Arc<GreenNode>, String>> = vec![entry];
    let through_vec = entries[0](source).expect("json parses");
    assert_eq!(through_vec, tree);
}

#[test]
fn generic_consumers_drive_the_trait() {
    let source = r"[true, null]";
    let tree = parse_through::<JsonPack>(source).expect("json parses");
    assert_eq!(tree.kind, packs_json::reference::ROOT_KIND);
    let rejected = parse_through::<RejectingPack>("");
    assert!(
        rejected.is_err(),
        "the structural Err side survives the bridge"
    );
    assert_eq!(
        rejected.expect_err("checked above"),
        "empty input rejected",
        "the bridge maps ParseFailure to the packs' String contract"
    );
}

#[test]
fn the_bridge_stays_lossless_on_malformed_input() {
    // Recovery keeps every pack parse lossless — the §11.2 invariant
    // `render(parse(x)) == x` must hold through the bridge, ERROR
    // regions included, on input the pack cannot place.
    let malformed = "{,}";
    let entry = parse_fn::<JsonPack>();
    let tree = entry(malformed).expect("recovered parse");
    let source = runtime_core::input::Source::from_str_unchecked(malformed);
    assert_eq!(
        tree.render(&source),
        malformed,
        "the bridge keeps the losslessness invariant on malformed input"
    );
}

#[test]
fn abi_tag_equality_is_the_compatibility_relation() {
    assert_eq!(AbiTag::RUNTIME, AbiTag { events: 1, tree: 1 });
    assert!(AbiTag::RUNTIME.compatible_with(AbiTag::RUNTIME));
    // Either substrate moving alone breaks compatibility — the pack must
    // regenerate against the runtime (the §9.5 contract).
    assert!(!AbiTag { events: 2, tree: 1 }.compatible_with(AbiTag::RUNTIME));
    assert!(!AbiTag { events: 1, tree: 2 }.compatible_with(AbiTag::RUNTIME));
    assert!(JsonPack::ABI.compatible_with(AbiTag::RUNTIME));
    assert_eq!(<JsonPack as Language>::NAME, "json");
}
