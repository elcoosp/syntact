//! Example: §7.8's build-time query validation — *"every pattern in
//! `queries/*.scm-q` is validated against the grammar (unknown node
//! kinds/fields are build errors — DX win over tree-sitter where query
//! typos surface at runtime)"* over a live §5.2 package. The package
//! (the canonical JSON fixture split across `manifest.kdl`,
//! `grammar.kdl`, `tokens.kdl`) carries a `queries/` directory; each
//! pattern compiles against the package's own kind name space (the
//! packs' `KIND_NAMES` convention: tree-visible rules first, then
//! tree-visible tokens), a good pattern reports its captures, and a
//! typo'd kind refuses with the byte — before any parser runs.
//!
//! This is the same validation `syntact check`/`syntact build` run on
//! every package input (`crates/cli/src/lib.rs`,
//! [`cli`]'s `load_grammar_input`).
//!
//! Run: `cargo run -p cli --example package_queries`

use std::fs;

use gir_syntax::load_package;

/// The package's `manifest.kdl`.
const MANIFEST_KDL: &str = "manifest \"json\" version=\"1.0.0\" opt-level=\"o1\"\n";

/// The package's `grammar.kdl`.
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

/// The package's `tokens.kdl`.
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

fn main() {
    // The package on disk, with its `queries/` half (§5.2's layout).
    let dir = std::env::temp_dir().join(format!(
        "syntact-example-package-queries-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("queries")).expect("package root");
    fs::write(dir.join("manifest.kdl"), MANIFEST_KDL).expect("manifest.kdl");
    fs::write(dir.join("grammar.kdl"), GRAMMAR_KDL).expect("grammar.kdl");
    fs::write(dir.join("tokens.kdl"), TOKENS_KDL).expect("tokens.kdl");
    fs::write(
        dir.join("queries").join("pairs.scm-q"),
        "(object (string) @key (number) @val)",
    )
    .expect("pairs.scm-q");

    let package = load_package(&dir).expect("the package loads");
    println!(
        "package queries: {:?}",
        package
            .queries
            .iter()
            .map(|query| &query.name)
            .collect::<Vec<_>>()
    );

    // The §7.8 validation step: compile against the package's own
    // kinds — the good pattern reports its captures.
    let compiled = query::compile(&package.queries[0].text, &package.kind_resolver())
        .expect("the pattern compiles against the package's kinds");
    println!("pairs.scm-q captures: {:?}", compiled.capture_names);

    // The DX win: a typo'd kind refuses at build time, with the byte.
    let typo = "(objct (string) @key)";
    let error = query::compile(typo, &package.kind_resolver()).expect_err("the typo refuses");
    println!(
        "typo refused: {} at byte {}",
        error.message, error.span.start
    );

    let _ = fs::remove_dir_all(&dir);
}
