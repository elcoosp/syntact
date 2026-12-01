//! Example: the §5.2 package loader — roadmap §5.2's *"Package layout
//! (v2)"* as a working directory. One JSON grammar package (the
//! canonical fixture's grammar split across `manifest.kdl`,
//! `grammar.kdl`, and `tokens.kdl`) loads through
//! [`gir_syntax::load_package`]: the manifest's identity is enforced
//! against the `language` node, its dialects extend the declared set,
//! the provenance rows record which file contributed which section,
//! and the merged document lowers to exactly the IR the equivalent
//! single-file load produces — the package seam is structure, not a
//! new dialect.
//!
//! Run: `cargo run -p cli --example package_load`

use std::fs;

/// The package's `manifest.kdl` (§5.2: *"manifest.kdl — metadata,
/// capabilities, opt-level, dialects"*).
const MANIFEST_KDL: &str = "manifest \"json\" version=\"1.0.0\" opt-level=\"o1\" capabilities=\"parse,validate\" dialects=\"core\"\n";

/// The package's `grammar.kdl` (the `language` metadata node rides
/// beside the rules, the canonical fixture's shape).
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

/// The equivalent single document: the sections merged in §5.2's
/// listing order, the manifest's `dialects` inlined onto the
/// `language` node (§5.4 row 6's mapping).
fn single_document() -> String {
    let grammar = GRAMMAR_KDL.replace(
        "language \"json\" version=\"1.0.0\" extension=\"json\"",
        "language \"json\" version=\"1.0.0\" extension=\"json\" dialects=\"core\"",
    );
    format!("{grammar}\n{TOKENS_KDL}")
}

fn main() {
    // Write the package directory (the example's fixture on disk).
    let dir = std::env::temp_dir().join(format!("syntact-example-package-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("package root");
    fs::write(dir.join("manifest.kdl"), MANIFEST_KDL).expect("manifest.kdl");
    fs::write(dir.join("grammar.kdl"), GRAMMAR_KDL).expect("grammar.kdl");
    fs::write(dir.join("tokens.kdl"), TOKENS_KDL).expect("tokens.kdl");

    // The §5.2 load: manifest, merged document, provenance.
    let package = gir_syntax::load_package(&dir).expect("the package loads");
    println!(
        "manifest: `{}` v{} — opt-level {}, capabilities [{}], dialects {:?}",
        package.manifest.name,
        package.manifest.version,
        package.manifest.opt_level.as_str(),
        package.manifest.capabilities.join(","),
        package.manifest.dialects,
    );
    for file in &package.layout {
        println!("{}: {}", file.name, file.sections.join(", "));
    }

    // The parity oracle: the package lowers to the same IR as the
    // equivalent single document.
    let single = gir_syntax::load(&single_document()).expect("the single document loads");
    assert_eq!(
        package.to_grammar().expect("package lowers"),
        single.to_grammar().expect("single lowers"),
        "the package seam is structure, not a new dialect"
    );
    println!("IR parity with the single-document load: ok");

    // The same input through the CLI's grammar half (the §5.2
    // directory is a first-class `check`/`build`/`conflicts`/`test-all`
    // input): `cargo run -p syntact -- check <dir>`

    let _ = fs::remove_dir_all(&dir);
}
