//! Example: the §5.2 package `corpus/` — the roadmap §5.2 anatomy's
//! *"corpus/ — conformance cases (+ expectations)"* as a working
//! directory. One JSON grammar package (the canonical fixture split
//! across `manifest.kdl`, `grammar.kdl`, and `tokens.kdl`) declares a
//! `corpus/` directory in the harness corpus format (issue 017:
//! `=== name`, `tolerated N`, `---`, verbatim body); the example loads
//! the package, parses the declared corpus through
//! [`harness::corpus::Corpus::parse`], and runs the §7.4 cross-backend
//! oracle over the cases through [`cli::testall::run`] — the
//! differential documents come from the package, and each case's
//! `tolerated` line rides along as its budget (the CLI's
//! `syntact test-all <PKG>` does exactly this when no FILE arguments
//! are given).
//!
//! Run: `cargo run -p cli --example package_corpus`

use std::fs;

use cli::testall::{self, CorpusDoc};
use harness::corpus::Corpus;

/// The package's `manifest.kdl`.
const MANIFEST_KDL: &str = "manifest \"json\" version=\"1.0.0\" opt-level=\"o1\"\n";

/// The package's `grammar.kdl` (the `language` node rides beside the
/// rules, the canonical fixture's shape).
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

/// The package's `corpus/objects.corpus`: three cases — one clean
/// object, one broken object within a `tolerated 2` budget (the
/// "+ expectations" half of §5.2's corpus line: the descent engine's
/// error count rides the budget), one clean number.
const CORPUS_OBJECTS: &str = "=== clean object\ntolerated 0\n---\n{\"name\": \"syntact\"}\n\
=== broken object\ntolerated 2\n---\n{\"a\": }\n\
=== clean number\ntolerated 0\n---\n42\n";

fn main() {
    // Write the package directory (the example's fixture on disk).
    let dir = std::env::temp_dir().join(format!(
        "syntact-example-package-corpus-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("corpus")).expect("package root");
    fs::write(dir.join("manifest.kdl"), MANIFEST_KDL).expect("manifest.kdl");
    fs::write(dir.join("grammar.kdl"), GRAMMAR_KDL).expect("grammar.kdl");
    fs::write(dir.join("tokens.kdl"), TOKENS_KDL).expect("tokens.kdl");
    fs::write(dir.join("corpus").join("objects.corpus"), CORPUS_OBJECTS).expect("corpus file");

    // The §5.2 load: the corpus discovery rides the package load,
    // sorted by file name.
    let package = gir_syntax::load_package(&dir).expect("the package loads");
    println!(
        "package `{}` — {} corpus file(s) declared",
        package.manifest.name,
        package.corpus.len(),
    );

    // The consumer half: the corpus format is the harness's (issue
    // 017) — the loader carried the text verbatim, the format parse
    // happens at the seam's consumer.
    let mut corpus = Vec::new();
    for file in &package.corpus {
        let cases = Corpus::parse(&file.text).expect("the corpus parses");
        for case in cases.cases() {
            println!(
                "case `{}` — tolerated {} error(s)",
                case.name, case.tolerated,
            );
            corpus.push(CorpusDoc {
                name: format!("corpus/{}#{}", file.name, case.name),
                source: case.source.clone(),
                tolerated: Some(case.tolerated),
            });
        }
    }

    // The §7.4 oracle over the package's own documents: the merged
    // document is the grammar text (what `syntact test-all <PKG>`
    // feeds it).
    let grammar_text = gir_syntax::render(&package.doc);
    let report = testall::run(&grammar_text, &corpus).expect("the oracle runs");
    for document in &report.documents {
        println!(
            "{:<24} descent_errors={} tolerated={:?} agree={}",
            document.name, document.descent_errors, document.tolerated, document.agree,
        );
    }
    println!(
        "verdict: {}/{} agree, budgets exceeded: {}",
        report.agreements,
        report.documents.len(),
        report.budget_exceeded,
    );

    let _ = fs::remove_dir_all(&dir);
}
