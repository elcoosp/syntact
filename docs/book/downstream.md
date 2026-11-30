# The downstream query layer

`runtime-core::query` is the §7.8 seam: a pack's derived data —
symbols, folding regions, the scopes-lite tree — lives behind salsa
tracked queries over the green tree, with durability-tiered file inputs
and revision-driven invalidation. The pack LSP's document model serves
the editor session; this layer is the programmatic seam over the same
derived products, for tools that hold long-lived databases of many
documents and re-derive on edit (the rust-analyzer/ruff-`ty` pattern
§2.3 cites).

Three pieces compose it:

- **`SourceFile`** — the file input. Text is written once through the
  builder with an explicit [`Durability`] tier and changed only through
  the generated `set_text` setter — never mutated in place, so salsa
  revisions own all invalidation (durability tiers let cheap-to-reparse
  documents flush before precious ones).
- **`DownstreamDb`** — the pack configuration: the parse entry (the
  registry's `ParseFn` shape, kept structural so the kernel does not
  depend on the registry) plus the node kinds promoted to each product.
  A pack is a construction-time constant of a DB, not a parameter.
- **The queries** — `parse_tree` (tracked, LRU 128), `index` (one DFS
  per text version: spans, parent links, first-significant-token
  spans), and the filters over that memoized layer: `symbols` (named by
  the first significant token — the pack LSP outline's rule), `folds`
  (line bounds), `scopes` (the scopes-lite tree). A document's derived
  data costs one parse and one DFS per text version, however many
  products you read.

The recipe pins the seam end to end against the JSON pack — derived
data for two files, then an edit that re-derives one while the other's
memoized `Arc` survives untouched:

```rust
// Recipe: derive editor-shaped data through the downstream query layer.
//
// The §7.8 seam puts a pack's derived data (symbols, scopes-lite,
// folds) behind salsa tracked queries over the green tree:
// `SourceFile` is the durability-tiered input, the DB supplies the
// pack's parse entry plus the kinds promoted to each product, and
// revision-driven invalidation re-derives only what changed. This
// recipe drives the whole seam against the JSON pack and pins both
// invalidation halves: the edited file recomputes, the untouched file's
// memoized `Arc` survives.

use std::sync::Arc;

use packs_json::kinds as jk;
use salsa::{Durability, Setter};

use runtime_core::query::{DownstreamDb, ParseFn, SourceFile};

/// The recipe DB: the JSON pack's parse entry, JSON kinds promoted to
/// the derived products.
#[salsa::db]
#[derive(Default)]
struct RecipeDb {
    storage: salsa::Storage<Self>,
}

#[salsa::db]
impl salsa::Database for RecipeDb {}

#[salsa::db]
impl DownstreamDb for RecipeDb {
    fn parse_fn(&self) -> ParseFn {
        packs_json::parse
    }

    fn symbol_kinds(&self) -> &'static [u16] {
        &[jk::PAIR]
    }

    fn fold_kinds(&self) -> &'static [u16] {
        &[jk::OBJECT, jk::ARRAY]
    }

    fn scope_kinds(&self) -> &'static [u16] {
        &[jk::OBJECT, jk::ARRAY]
    }
}

#[test]
fn downstream_queries_derive_editor_data() {
    let mut db = RecipeDb::default();
    let doc = SourceFile::builder(r#"{"name": "syntact", "rows": [1, 2]}"#.to_string())
        .text_durability(Durability::HIGH)
        .new(&db);

    // Symbols: `PAIR` nodes named by their first significant token (the
    // key string) — the pack LSP outline's rule, over the tracked parse.
    let symbols = runtime_core::query::symbols(&db, doc);
    let names: Vec<&str> = symbols
        .iter()
        .map(|symbol| symbol.name.as_deref().unwrap_or("?"))
        .collect();
    assert_eq!(names, ["\"name\"", "\"rows\""]);

    // Folds: line bounds for the `OBJECT`/`ARRAY` regions an editor
    // collapses.
    let folds = runtime_core::query::folds(&db, doc);
    assert_eq!(folds.len(), 2, "the object and its array fold");
    assert!(folds.iter().all(|fold| fold.start_line == fold.end_line));

    // The scopes-lite tree: scope-kind nodes with their nearest
    // scope-kind ancestor parents.
    let scopes = runtime_core::query::scopes(&db, doc);
    assert_eq!(scopes.scopes.len(), 2, "object + array scopes");

    // Revision semantics: an unrelated file's memoized symbols survive
    // the edit untouched (same allocation); the edited file re-derives.
    let other = SourceFile::builder("[]".to_string())
        .text_durability(Durability::MEDIUM)
        .new(&db);
    let other_symbols = runtime_core::query::symbols(&db, other);
    doc.set_text(&mut db)
        .with_durability(Durability::HIGH)
        .to(r#"{"name": "syntact", "rows": [1, 2, 3]}"#.to_string());
    let doc_after = runtime_core::query::symbols(&db, doc);
    let other_after = runtime_core::query::symbols(&db, other);
    assert!(
        !Arc::ptr_eq(&symbols, &doc_after),
        "the edited file re-derives"
    );
    assert_eq!(doc_after.len(), 2, "still two pairs, new spans");
    assert!(
        Arc::ptr_eq(&other_symbols, &other_after),
        "the untouched file stays memoized"
    );
}
```

Two contracts worth knowing before you build on it:

- **Cross-file isolation** — editing file A recomputes A and leaves
  file B's memoized queries untouched; a same-text write still bumps
  the revision (salsa's setter does no value dedup), so the derived
  data is always freshly owned per text version. The gates live in
  `crates/runtime-core/tests/query_downstream.rs`, the economics in
  `crates/bench/benches/downstream.rs` (cold parse/derive, memoized
  re-query, revision-driven recompute).
- **DB config is untracked** — the `DownstreamDb` methods are
  construction-time constants of a DB (a pack does not change identity
  mid-session); reading them inside a tracked query is an untracked
  read by salsa's rules, so a DB that mutated them would
  under-invalidate. Keep them constant and the layer is sound.

Salsa 0.28 is pinned by ADR-012's "depend for: salsa" — the
cross-file incremental invalidation comes from its revisions, not from
the tree layer.

Next: [recovery](recovery.md) — what happens when the input is broken.
