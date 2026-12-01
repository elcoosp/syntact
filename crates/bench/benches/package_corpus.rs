//! Criterion suite (roadmap §5.2's *"corpus/ — conformance cases
//! (+ expectations)"*): the package corpus seam's costs — what the
//! `corpus/` directory adds to the package load and what parsing the
//! declared corpus through the harness format (issue 017) costs.
//!
//! - `package/corpus_load` — the full package load over a §5.2
//!   package whose `corpus/` directory carries two corpus files
//!   (discovery + verbatim reads ride the load);
//! - `package/load` — the same package without `corpus/` (the
//!   baseline the corpus discovery wraps);
//! - `package/corpus_parse` — the harness corpus format parse over
//!   the discovered text (the consumer-side half the CLI's
//!   `test-all`/`conflicts` run before the oracle or the heatmap).
//!
//! Run-fast config (issue 018): the budgets are enforced by the test
//! suite; benches exist to watch trends.

use std::fs;
use std::path::PathBuf;
use std::sync::OnceLock;

use criterion::{Criterion, criterion_group, criterion_main};
use gir_syntax::load_package;
use harness::corpus::Corpus;

/// The package's `grammar.kdl` half (the cli package test's fixture).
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

/// The package's `tokens.kdl` half.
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

/// The package's `manifest.kdl` half.
const MANIFEST_KDL: &str =
    "manifest \"json\" version=\"1.0.0\" opt-level=\"o1\" capabilities=\"parse,validate\"\n";

/// The `corpus/objects.corpus` file: three cases spanning the fixture
/// (the §5.2 corpus/ shape — `tolerated` budgets included).
const CORPUS_OBJECTS: &str = "=== clean object\ntolerated 0\n---\n{\"name\": \"syntact\"}\n\
=== nested object\ntolerated 0\n---\n{\"a\": {\"b\": [1, 2, null]}}\n\
=== broken object\ntolerated 2\n---\n{\"a\": }\n";

/// The `corpus/arrays.corpus` file.
const CORPUS_ARRAYS: &str = "=== clean array\ntolerated 0\n---\n[1, \"two\", false]\n";

/// The package with a `corpus/` directory, written once under the OS
/// temp dir.
fn corpus_package_dir() -> &'static PathBuf {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        let dir = std::env::temp_dir().join(format!(
            "syntact-bench-package-corpus-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("corpus")).expect("corpus dir");
        fs::write(dir.join("manifest.kdl"), MANIFEST_KDL).expect("manifest");
        fs::write(dir.join("grammar.kdl"), GRAMMAR_KDL).expect("grammar");
        fs::write(dir.join("tokens.kdl"), TOKENS_KDL).expect("tokens");
        fs::write(dir.join("corpus").join("objects.corpus"), CORPUS_OBJECTS).expect("corpus file");
        fs::write(dir.join("corpus").join("arrays.corpus"), CORPUS_ARRAYS).expect("corpus file");
        dir
    })
}

/// The same package without `corpus/`, written once.
fn plain_package_dir() -> &'static PathBuf {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        let dir = std::env::temp_dir().join(format!(
            "syntact-bench-package-plain-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("package root");
        fs::write(dir.join("manifest.kdl"), MANIFEST_KDL).expect("manifest");
        fs::write(dir.join("grammar.kdl"), GRAMMAR_KDL).expect("grammar");
        fs::write(dir.join("tokens.kdl"), TOKENS_KDL).expect("tokens");
        dir
    })
}

/// The corpus text the parse bench feeds (read once from the
/// discovered fixture — the same bytes the loader surfaces).
fn corpus_text() -> &'static String {
    static TEXT: OnceLock<String> = OnceLock::new();
    TEXT.get_or_init(|| {
        let package = load_package(corpus_package_dir()).expect("loads");
        package
            .corpus
            .iter()
            .find(|file| file.name == "objects.corpus")
            .expect("objects.corpus discovered")
            .text
            .clone()
    })
}

fn package_corpus(c: &mut Criterion) {
    c.bench_function("package/corpus_load", |b| {
        b.iter(|| load_package(corpus_package_dir()).expect("loads"));
    });
    c.bench_function("package/load", |b| {
        b.iter(|| load_package(plain_package_dir()).expect("loads"));
    });
    c.bench_function("package/corpus_parse", |b| {
        b.iter(|| Corpus::parse(corpus_text()).expect("parses"));
    });
}

criterion_group!(benches, package_corpus);
criterion_main!(benches);
