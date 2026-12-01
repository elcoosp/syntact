//! Package-mode CLI integration tests: `check`/`build` over a §5.2
//! package directory (roadmap §5.2, *"Package layout (v2)"*), driven
//! through [`cli::run`] against real fixture directories like every
//! other subcommand suite.
//!
//! Plan line pinned (§5.2): *"manifest.kdl — metadata, capabilities,
//! opt-level, dialects; grammar.kdl — syntax rules; tokens.kdl —
//! tokens, literals, keywords, trivia policy"* — the CLI's grammar
//! commands accept the package layout as an input, with the load
//! verdict staying the exit code and the manifest refusing by name.

use std::fs;

/// The canonical JSON grammar surface (the `grammar.kdl` half — the
/// `language` metadata node rides with the rules, the canonical
/// fixture's shape; `value` carries `node="true"` so the descent
/// lowering's transparent-cycle rule is satisfied, the
/// `descent_lower::JSON_GRAMMAR` fixture's marking).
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

const MANIFEST_KDL: &str =
    "manifest \"json\" version=\"1.0.0\" opt-level=\"o1\" capabilities=\"parse,validate\"\n";

/// A valid JSON document for the corpus-shaped commands.
const GOOD_JSON: &str = "{\n  \"a\": [1, 2],\n  \"b\": \"x\"\n}\n";

/// Write `content` to a uniquely named temp file; returns its path
/// (the cli.rs fixture convention).
fn temp_file(name: &str, content: &str) -> std::path::PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .subsec_nanos();
    let path =
        std::env::temp_dir().join(format!("syntact-cli-{}-{nanos}-{name}", std::process::id()));
    fs::write(&path, content).expect("write fixture");
    path
}

/// Per-call unique directory suffix (tests run in parallel; two
/// fixtures with the same shape must not collide).
static FIXTURE_ID: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Write `files` into a fresh unique package directory.
fn package_dir(files: &[(&str, &str)]) -> std::path::PathBuf {
    let id = FIXTURE_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir =
        std::env::temp_dir().join(format!("syntact-cli-package-{}-{}", std::process::id(), id));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("package root");
    for (name, text) in files {
        fs::write(dir.join(name), text).expect("package file write");
    }
    dir
}

#[test]
fn check_and_build_accept_a_package_directory() {
    let dir = package_dir(&[
        ("manifest.kdl", MANIFEST_KDL),
        ("grammar.kdl", GRAMMAR_KDL),
        ("tokens.kdl", TOKENS_KDL),
    ]);
    let path = dir.to_str().expect("path");
    assert_eq!(cli::run(["check", path]).expect("runs"), cli::OK);
    assert_eq!(cli::run(["build", path]).expect("runs"), cli::OK);
    assert_eq!(
        cli::run(["conflicts", path]).expect("runs"),
        cli::OK,
        "conflicts takes the same package input"
    );
    // The §7.4 oracle consumes the same seam: the package's canonical
    // merged document is what feeds it.
    let doc = temp_file("corpus.json", GOOD_JSON);
    assert_eq!(
        cli::run(["test-all", path, doc.to_str().expect("doc path")]).expect("runs"),
        cli::OK,
        "test-all takes the same package input"
    );
}

#[test]
fn a_package_missing_its_manifest_is_a_usage_error() {
    let dir = package_dir(&[("grammar.kdl", GRAMMAR_KDL), ("tokens.kdl", TOKENS_KDL)]);
    let path = dir.to_str().expect("path");
    assert_eq!(
        cli::run(["check", path]).expect("runs"),
        cli::USAGE,
        "missing manifest.kdl is IO-shaped (exit 2), named by the refusal"
    );
}

#[test]
fn a_package_with_broken_content_is_a_negative_verdict() {
    // Identity mismatch: the manifest names another language than the
    // grammar's `language` node — a readable input that refuses, so
    // the verdict class (exit 1) applies.
    let manifest = MANIFEST_KDL.replace("manifest \"json\"", "manifest \"toml\"");
    let dir = package_dir(&[
        ("manifest.kdl", &manifest),
        ("grammar.kdl", GRAMMAR_KDL),
        ("tokens.kdl", TOKENS_KDL),
    ]);
    let path = dir.to_str().expect("path");
    assert_eq!(cli::run(["check", path]).expect("runs"), cli::FAIL);

    // Unparseable grammar half: same class.
    let dir = package_dir(&[
        ("manifest.kdl", MANIFEST_KDL),
        ("grammar.kdl", "grammar {\n    broken\n}\n"),
    ]);
    let path = dir.to_str().expect("path");
    assert_eq!(cli::run(["check", path]).expect("runs"), cli::FAIL);
}

#[test]
fn package_queries_validate_at_build_time() {
    // §7.8's build-time bullet: *"every pattern in `queries/*.scm-q` is
    // validated against the grammar (unknown node kinds/fields are
    // build errors — DX win over tree-sitter where query typos surface
    // at runtime)"*. A good pattern rides any check; a typo'd kind is
    // a negative verdict naming the file.
    let good = package_dir(&[
        ("manifest.kdl", MANIFEST_KDL),
        ("grammar.kdl", GRAMMAR_KDL),
        ("tokens.kdl", TOKENS_KDL),
    ]);
    fs::create_dir_all(good.join("queries")).expect("queries dir");
    fs::write(
        good.join("queries").join("pairs.scm-q"),
        "(object (string) @key (number) @val)",
    )
    .expect("query file");
    let path = good.to_str().expect("path");
    assert_eq!(cli::run(["check", path]).expect("runs"), cli::OK);
    assert_eq!(cli::run(["build", path]).expect("runs"), cli::OK);

    let typo = package_dir(&[
        ("manifest.kdl", MANIFEST_KDL),
        ("grammar.kdl", GRAMMAR_KDL),
        ("tokens.kdl", TOKENS_KDL),
    ]);
    fs::create_dir_all(typo.join("queries")).expect("queries dir");
    fs::write(
        typo.join("queries").join("typo.scm-q"),
        "(objct (string) @key)",
    )
    .expect("query file");
    let path = typo.to_str().expect("path");
    assert_eq!(
        cli::run(["check", path]).expect("runs"),
        cli::FAIL,
        "the typo'd kind refuses the check (exit 1)"
    );
    assert_eq!(cli::run(["build", path]).expect("runs"), cli::FAIL);
}

#[test]
fn a_package_build_emits_the_compiling_crate() {
    // `-o` over a package lowers and emits exactly as the document
    // path does (issue 045's gate over the §5.2 input shape).
    let dir = package_dir(&[
        ("manifest.kdl", MANIFEST_KDL),
        ("grammar.kdl", GRAMMAR_KDL),
        ("tokens.kdl", TOKENS_KDL),
    ]);
    let out = std::env::temp_dir().join(format!(
        "syntact-cli-package-out-{}-{}",
        std::process::id(),
        dir.file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("x")
    ));
    let _ = fs::remove_dir_all(&out);
    let code = cli::run([
        "build",
        dir.to_str().expect("path"),
        "-o",
        out.to_str().expect("out path"),
    ])
    .expect("runs");
    assert_eq!(code, cli::OK);
    let lib = out.join("src").join("lib.rs");
    assert!(lib.exists(), "the emitted crate carries src/lib.rs");
    fs::remove_dir_all(&out).expect("cleanup");
}
