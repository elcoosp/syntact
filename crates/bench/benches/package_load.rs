//! Criterion suite (roadmap §5.2's *"Package layout (v2)"*): the
//! §5.2 package loader's costs beside the equivalent single-document
//! load — what the directory seam adds over the document walk.
//!
//! - `package/load` — the full package load: seven-file role walk,
//!   manifest parse, merged-document load, queries discovery;
//! - `document/load` — the equivalent single `.gir` document through
//!   [`gir_syntax::load`] (the baseline the package seam wraps).
//!
//! Run-fast config (issue 018): the budgets are enforced by the test
//! suite; benches exist to watch trends.

use std::fs;
use std::path::PathBuf;
use std::sync::OnceLock;

use criterion::{Criterion, criterion_group, criterion_main};
use gir_syntax::{load, load_package};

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

/// The package directory, written once under the OS temp dir.
fn package_dir() -> &'static PathBuf {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        let dir =
            std::env::temp_dir().join(format!("syntact-bench-package-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("package root");
        fs::write(dir.join("manifest.kdl"), MANIFEST_KDL).expect("manifest");
        fs::write(dir.join("grammar.kdl"), GRAMMAR_KDL).expect("grammar");
        fs::write(dir.join("tokens.kdl"), TOKENS_KDL).expect("tokens");
        dir
    })
}

/// The equivalent single document (the package's sections merged in
/// §5.2's listing order, the manifest's dialects inlined).
fn single_document() -> String {
    format!("{GRAMMAR_KDL}\n{TOKENS_KDL}")
}

fn package_load(c: &mut Criterion) {
    c.bench_function("package/load", |b| {
        b.iter(|| load_package(package_dir()).expect("loads"));
    });
    let document = single_document();
    c.bench_function("document/load", |b| {
        b.iter(|| load(&document).expect("loads"));
    });
}

criterion_group!(benches, package_load);
criterion_main!(benches);
