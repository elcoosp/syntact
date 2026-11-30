//! Example: the `Language` trait seam — roadmap §8's "traits
//! (runtime-core)" block with §9.5's contract (*"Generated crates pin
//! `runtime-core` by semver + `AbiTag` (compile-time check)"*), wired
//! through the canonical registry.
//!
//! One document, three faces, one behavior: the trait face
//! ([`runtime_core::language::Language::parse`]), the structural face
//! (the pack's `fn(&str) -> Result<Arc<GreenNode>, String>` entry the
//! registry stores), and the generic bridge
//! ([`runtime_core::language::parse_fn`]) a consumer hands to the
//! registry ([`pack_registry::PackEntry::for_language`]). The §9.5 ABI
//! pin rides each pack crate (`const _: () = <Pack as Pinned>::PIN;`), so
//! a pack built against a foreign runtime ABI never reaches this example.
//!
//! Run: `cargo run -p cli --example language_seam`

use runtime_core::language::{Language, parse_fn};
use runtime_core::tree::GreenNode;
use std::sync::Arc;

/// A generic consumer (the §8 sketch's point): hosts code against
/// `L: Language`, not against one pack.
fn parse_through<L>(source: &str) -> Result<Arc<GreenNode>, String>
where
    L: Language<Green = Arc<GreenNode>>,
{
    parse_fn::<L>()(source)
}

fn main() {
    let source = r#"{"name": "syntact", "n": 42}"#;

    // The identity half: NAME + ABI per pack (the §8 trait constants).
    println!(
        "json: NAME = {:?}, ABI compatible = {}",
        <packs_json::Json as Language>::NAME,
        packs_json::Json::ABI.compatible_with(runtime_core::language::AbiTag::RUNTIME)
    );

    // The parse half: the trait face vs the structural face — one tree.
    let through_trait = parse_through::<packs_json::Json>(source).expect("json parses");
    let structural = packs_json::parse(source).expect("json parses");
    println!(
        "trait face == structural face: {}",
        through_trait == structural
    );
    println!(
        "root kind = {:#x}, text_len = {} (byte-faithful: {})",
        through_trait.kind,
        through_trait.text_len,
        through_trait.kind == packs_json::reference::ROOT_KIND
            && usize::try_from(through_trait.text_len).ok() == Some(source.len())
    );

    // The registry half: the canonical registry is built through
    // `PackEntry::for_language`, so the entry's name comes from
    // `Language::NAME` and its parse is the bridge.
    let registry = pack_registry::PackRegistry::reference();
    let entry = registry.get("json").expect("json registered");
    let through_entry = (entry.parse)(source).expect("json parses");
    println!(
        "registry entry ({} ext) parse == trait parse: {}",
        entry.extensions.len(),
        through_entry == through_trait
    );

    // The malformed half: recovery stays lossless through every face.
    let malformed = "{,}";
    println!(
        "malformed '{malformed}' lossless through the trait: {}",
        parse_through::<packs_json::Json>(malformed)
            .map(|tree| {
                tree.render(&runtime_core::input::Source::from_str_unchecked(malformed))
                    == malformed
            })
            .expect("recovery keeps it lossless")
    );
}
