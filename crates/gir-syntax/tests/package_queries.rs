//! The §7.8 build-time query validation TDD (roadmap §7.8's first
//! bullet): every pattern in `queries/*.scm-q` validates against the
//! grammar.
//!
//! Plan line pinned (§7.8): *"**Build time:** every pattern in
//! `queries/*.scm-q` is validated against the grammar (unknown node
//! kinds/fields are build errors — DX win over tree-sitter where query
//! typos surface at runtime)."*
//!
//! Before this suite nothing read a package's `queries/` directory:
//! the §7.8 build-time sentence had no package-side seam (the query
//! compiler validates against whatever resolver a host hands it — the
//! playground's POST /query — but no grammar-side name space existed
//! for a `.gir` package, and no build step compiled the package's own
//! query files). This suite pins the seam data: the package's
//! node-kind name space follows the shipped packs' `KIND_NAMES`
//! convention (tree-visible rules first, then tree-visible tokens, ids
//! strictly ascending — `packs/json/src/lib.rs`), the queries
//! directory is discovered sorted for determinism, and a pattern
//! compiles against the package's own kinds through the query
//! compiler's existing [`query::KindResolver`] contract.

use std::fs;
use std::sync::atomic::{AtomicUsize, Ordering};

use gir_syntax::{OptLevel, load_package};
use query::KindResolver;

/// The package fixture (the cli package test's grammar).
const GRAMMAR_KDL: &str = r#"language "json" version="1.0.0" extension="json"

grammar {
    value      kind=alt object array string number node="true"
    object     kind=seq lbrace pair-list rbrace node="true" reuse="true"
    pair-list  kind=sep element=pair separator="," allow-trailing="true"
    pair       kind=seq string colon value
    array      kind=seq lbrack value-list rbrack
    value-list kind=sep element=value separator=","
}
"#;

const TOKENS_KDL: &str = r#"tokens {
    number  kind=re "[0-9]+" node="true"
    string  kind=re "\"[^\"\\\\]*\"" node="true"
    lbrace  kind=lit "{"
    rbrace  kind=lit "}"
    lbrack  kind=lit "["
    rbrack  kind=lit "]"
    colon   kind=lit ":"
    comma   kind=lit ","
    ws      kind=re "[ \\t\\r\\n]+" trivia="true"
}
"#;

const MANIFEST_KDL: &str = "manifest \"json\" version=\"1.0.0\" opt-level=\"o1\"\n";

/// Per-call unique directory suffix (tests run in parallel; two
/// fixtures with the same shape must not collide).
static FIXTURE_ID: AtomicUsize = AtomicUsize::new(0);

/// Write the fixture package, plus a `queries/` file per
/// `(name, text)` entry.
fn package_with_queries(queries: &[(&str, &str)]) -> std::path::PathBuf {
    let id = FIXTURE_ID.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "syntact-package-queries-{}-{}",
        std::process::id(),
        id
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("package root");
    fs::write(dir.join("manifest.kdl"), MANIFEST_KDL).expect("manifest");
    fs::write(dir.join("grammar.kdl"), GRAMMAR_KDL).expect("grammar");
    fs::write(dir.join("tokens.kdl"), TOKENS_KDL).expect("tokens");
    fs::create_dir_all(dir.join("queries")).expect("queries dir");
    for (name, text) in queries {
        fs::write(dir.join("queries").join(format!("{name}.scm-q")), text).expect("query file");
    }
    dir
}

#[test]
fn the_kind_name_space_follows_the_pack_convention() {
    // Tree-visible rules first (surface order), then tree-visible
    // tokens (surface order), ids strictly ascending — the shipped
    // packs' `kinds::KIND_NAMES` shape, so a package's query spelling
    // matches what a generated pack serves.
    let dir = package_with_queries(&[]);
    let package = load_package(&dir).expect("the package loads");
    assert_eq!(package.manifest.opt_level, OptLevel::O1);
    assert_eq!(
        package.kind_names(),
        vec![
            ("value".to_owned(), 0),
            ("object".to_owned(), 1),
            ("number".to_owned(), 2),
            ("string".to_owned(), 3),
        ]
    );
    // Non-node rules (`pair`, `pair-list`, …) and non-node tokens
    // (`lbrace`, `ws`, …) stay unresolvable: the documented subset
    // matches nodes.
    assert_eq!(package.kind_resolver().resolve("pair"), None);
    assert_eq!(package.kind_resolver().resolve("ws"), None);
}

#[test]
fn query_files_are_discovered_sorted_by_name() {
    let dir = package_with_queries(&[
        ("pairs", "(object (string) @key)"),
        ("counts", "(value) @v"),
    ]);
    let package = load_package(&dir).expect("the package loads");
    let names: Vec<&str> = package
        .queries
        .iter()
        .map(|query| query.name.as_str())
        .collect();
    assert_eq!(names, vec!["counts", "pairs"], "sorted, for determinism");
    assert!(package.queries[1].text.contains("@key"));
}

#[test]
fn a_package_query_compiles_against_the_package_kinds() {
    // §7.8's runtime shapes already compile against a resolver (the
    // playground's POST /query); the package's own kinds now serve the
    // same contract at build time.
    let dir = package_with_queries(&[("pairs", "(object (string) @key (number) @val)")]);
    let package = load_package(&dir).expect("the package loads");
    let compiled = query::compile(&package.queries[0].text, &package.kind_resolver())
        .expect("the pattern compiles against the package's kinds");
    assert_eq!(compiled.capture_names, vec!["key", "val"]);
}

#[test]
fn an_unknown_kind_refuses_with_its_span() {
    // §7.8's parenthetical: *"unknown node kinds/fields are build
    // errors — DX win over tree-sitter where query typos surface at
    // runtime"*. A typo'd kind refuses through the same
    // [`query::QueryError`] the compiler always reports, span included.
    let dir = package_with_queries(&[("typo", "(objct (string) @key)")]);
    let package = load_package(&dir).expect("the package loads");
    let error = query::compile(&package.queries[0].text, &package.kind_resolver())
        .expect_err("the typo refuses");
    assert!(
        error.message.to_lowercase().contains("objct"),
        "the refusal names the unknown kind: {error:?}"
    );
    assert_eq!(error.span.start, 1, "the span points at the pattern");
}
