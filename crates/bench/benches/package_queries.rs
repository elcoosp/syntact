//! Criterion suite (roadmap §7.8's *"**Build time:** every pattern in
//! `queries/*.scm-q` is validated against the grammar"*): the
//! package-side build-time validation costs — the kind name space
//! construction and the per-pattern compile against it.
//!
//! - `package/kind_names` — the name space build (tree-visible rules
//!   then tokens, the packs' `KIND_NAMES` convention);
//! - `package/query_compile` — one `queries/*.scm-q` pattern compiled
//!   against the package's own kinds (the §7.8 validation step).
//!
//! Run-fast config (issue 018): the budgets are enforced by the test
//! suite; benches exist to watch trends.

use std::fs;
use std::path::PathBuf;
use std::sync::OnceLock;

use criterion::{Criterion, criterion_group, criterion_main};
use gir_syntax::load_package;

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

/// The §7.8 validation corpus: one realistic pattern per file.
const QUERY: &str = "(object (string) @key (number) @val)";

/// The package directory with its `queries/` half, written once.
fn package_dir() -> &'static PathBuf {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        let dir = std::env::temp_dir().join(format!(
            "syntact-bench-package-queries-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("queries")).expect("package root");
        fs::write(dir.join("manifest.kdl"), MANIFEST_KDL).expect("manifest");
        fs::write(dir.join("grammar.kdl"), GRAMMAR_KDL).expect("grammar");
        fs::write(dir.join("tokens.kdl"), TOKENS_KDL).expect("tokens");
        fs::write(dir.join("queries").join("pairs.scm-q"), QUERY).expect("query");
        dir
    })
}

fn package_queries(c: &mut Criterion) {
    let package = load_package(package_dir()).expect("loads");
    c.bench_function("package/kind_names", |b| {
        b.iter(|| package.kind_names());
    });
    c.bench_function("package/query_compile", |b| {
        b.iter(|| query::compile(&package.queries[0].text, &package.kind_resolver()));
    });
}

criterion_group!(benches, package_queries);
criterion_main!(benches);
