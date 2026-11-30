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
