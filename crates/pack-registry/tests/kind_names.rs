//! The registry's kind-name facet (TDD): one canonical name↔id table per
//! registered pack — the query-matcher's §7.8 kind space.
//!
//! Plan lines pinned (docs/architecture-and-roadmap.md):
//! - §9.3's pane list: *"Panes: source, tokens, CST …, parse-state
//!   trace overlay, lexer mode stack, recovery visualization …, query
//!   matcher, bench button"* — the query-matcher pane is the first
//!   remaining pane whose feeder endpoint can be built from in-tree
//!   dependencies, and it compiles query text against *the pack's own
//!   kind space*;
//! - §7.8: *"every pattern in `queries/*.scm-q` is validated against
//!   the grammar (unknown node kinds/fields are build errors)"* — the
//!   same validation, per registered pack, needs a canonical kind-name
//!   resolver; before this facet every consumer hand-rolled one
//!   (`JsonKinds` fixtures in the query tests, the benches, the fuzz
//!   probe), the registry's "one canonical registration" convention
//!   applied to kind names.
//!
//! The facet is data (`PackEntry::kind_names`): the names are the
//! packs' own `kinds` constants lowercased with `_` mapped to `-`
//! (kebab, the KDL surface's spelling), ids strictly ascending — the
//! emission discipline (ADR-013) applied to the table.

use pack_registry::PackRegistry;

/// Anchor expectations: `(pack, name, id)` triples every table must
/// resolve — the flagship packs' node kinds a query author writes first.
const ANCHORS: &[(&str, &str, u16)] = &[
    ("json", "object", 0),
    ("json", "pair", 2),
    ("json", "null", 7),
    ("toml", "table", 0),
    ("toml", "key-value", 2),
    ("ini", "section", 0),
    ("csv", "row", 0),
    ("csv", "field", 1),
    ("markdown", "heading", 0),
    ("python", "if", 0),
    ("python", "while", 2),
    ("typescript", "import", 0),
    ("typescript", "type-fn", 105),
    ("rust", "fn", 0),
    ("rust", "struct", 1),
    ("c", "declaration", 0),
    ("c", "function", 1),
    ("sql", "statement", 0),
    ("sql", "select", 2),
];

#[test]
fn every_registered_pack_exposes_its_kind_names() {
    let registry = PackRegistry::reference();
    for name in &registry.names() {
        let entry = registry
            .get(name)
            .unwrap_or_else(|| panic!("pack {name} registered"));
        let names = entry.kind_names;
        assert!(
            !names.is_empty(),
            "pack {name} exposes no kind names — the query matcher cannot compile anything against it"
        );
        // Ids strictly ascending (the diff-stable emission order; node
        // ids need not be contiguous — token kinds share the numeric
        // space between them, the packs' own module split).
        let mut last: Option<u16> = None;
        for (kind_name, id) in names {
            assert!(
                last.is_none_or(|previous| previous < *id),
                "pack {name}: kind {kind_name} id {id} breaks the ascending order"
            );
            last = Some(*id);
        }
        // Names unique — a duplicate would make one name resolve two ids.
        let mut seen: Vec<&str> = names.iter().map(|(kind_name, _)| *kind_name).collect();
        seen.sort_unstable();
        seen.dedup();
        assert_eq!(
            seen.len(),
            names.len(),
            "pack {name}: duplicate kind names in the table"
        );
    }
}

#[test]
fn anchors_resolve_through_the_registry() {
    let registry = PackRegistry::reference();
    for (pack, kind_name, id) in ANCHORS {
        let entry = registry
            .get(pack)
            .unwrap_or_else(|| panic!("pack {pack} registered"));
        let resolved = entry
            .kind_names
            .iter()
            .find(|(candidate, _)| candidate == kind_name)
            .map(|(_, resolved_id)| *resolved_id);
        assert_eq!(
            resolved,
            Some(*id),
            "pack {pack}: query name `{kind_name}` must resolve to kind {id}"
        );
    }
}

#[test]
fn unknown_names_stay_unresolved() {
    let registry = PackRegistry::reference();
    let entry = registry.get("json").expect("json registered");
    assert!(
        entry
            .kind_names
            .iter()
            .all(|(name, _)| *name != "nosuchkind"),
        "an unknown query name must stay unresolved — §7.8's build-error contract"
    );
}
