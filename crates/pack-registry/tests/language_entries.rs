//! The registry's `Language`-typed construction seam (roadmap §8's trait
//! sketch + §9.5's ABI contract, wired into the canonical registry):
//! `PackEntry::for_language` builds an entry from a pack's `Language`
//! impl — the entry's name is [`Language::NAME`], the parse is the trait
//! behind the structural fn shape, and the §9.5 compile-time ABI pin
//! fires on every construction.
//!
//! The gates:
//!
//! - the trait-built entry is the pack's own entry: the name comes from
//!   the impl's `NAME` constant and the parse matches the pack's
//!   structural `parse` fn byte-for-byte (flagship and malformed
//!   documents — recovery stays lossless through either face);
//! - the canonical `reference()` registry is built through the trait and
//!   still resolves on all three lookup axes;
//! - entry-for-entry, every registered pack's parse equals that pack's
//!   own structural fn — the trait seam adds no layer.

use pack_registry::{PackEntry, PackRegistry};

/// Documents exercising the flagship happy path and recovery (malformed
/// input must stay lossless through either face).
const DOCUMENTS: [&str; 3] = [r#"{"a": [1, 2]}"#, "{,}", ""];

#[test]
fn for_language_derives_the_entry_from_the_trait() {
    let entry = PackEntry::for_language::<packs_json::Json>(
        "json",
        &["json"][..],
        packs_json::reference::parse_events,
        packs_json::reference::error_message,
        packs_json::reference::ROOT_KIND,
        packs_json::kinds::KIND_NAMES,
    );
    assert_eq!(
        entry.name,
        <packs_json::Json as runtime_core::language::Language>::NAME,
        "the name is Language::NAME, not a duplicate literal"
    );
    assert_eq!(entry.name, "json");
    assert_eq!(entry.language_id, "json");
    assert_eq!(entry.root_kind, packs_json::reference::ROOT_KIND);
    for document in DOCUMENTS {
        let through_trait = (entry.parse)(document).expect("lossless recovery");
        let structural = packs_json::parse(document).expect("lossless recovery");
        assert_eq!(
            through_trait, structural,
            "the trait parse is the pack's own parse ({document:?})"
        );
    }
}

#[test]
fn the_reference_registry_is_trait_built_and_behavior_identical() {
    let registry = PackRegistry::reference();
    let expected: [(
        &'static str,
        fn(&str) -> Result<std::sync::Arc<runtime_core::tree::GreenNode>, String>,
    ); 10] = [
        ("json", packs_json::parse),
        ("toml", packs_toml::parse),
        ("python", packs_python::parse),
        ("typescript", packs_typescript::parse),
        ("rust", packs_rust::parse),
        ("c", packs_c::parse),
        ("sql", packs_sql::parse),
        ("ini", packs_ini::parse),
        ("csv", packs_csv::parse),
        ("markdown", packs_markdown::parse),
    ];
    let entries = registry.entries();
    assert_eq!(entries.len(), expected.len(), "all ten packs registered");
    for (entry, (name, structural)) in entries.iter().zip(expected.iter()) {
        assert_eq!(entry.name, *name, "registration order preserved");
        for document in DOCUMENTS {
            let through_trait = (entry.parse)(document).expect("lossless recovery");
            let direct = structural(document).expect("lossless recovery");
            assert_eq!(
                through_trait, direct,
                "identical trees through the trait and the structural fn ({} {document:?})",
                entry.name
            );
        }
    }
}

#[test]
fn lookups_work_on_the_trait_built_registry() {
    let registry = PackRegistry::reference();
    assert!(registry.get("json").is_some());
    assert!(
        registry.for_language("JSON").is_some(),
        "language ids stay case-insensitive"
    );
    assert_eq!(
        registry.for_extension(".MD").map(|entry| entry.name),
        Some("markdown"),
        "extension lookup keeps the dot/case tolerance"
    );
    assert_eq!(registry.names().len(), 10);
}
