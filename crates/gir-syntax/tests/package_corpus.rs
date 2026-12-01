//! The §5.2 package `corpus/` TDD (roadmap §5.2, *"Package layout
//! (v2)"*).
//!
//! Plan line pinned (§5.2): *"corpus/ — conformance cases
//! (+ expectations)"* — the package anatomy's fifth entry after the
//! seven KDL files and `queries/`.
//!
//! Before this suite the package loader read exactly the seven §5.2
//! KDL files plus `queries/` (`crates/gir-syntax/src/package.rs`
//! walks `ROLES` then `discover_queries`; no `corpus` identifier
//! exists anywhere under `crates/gir-syntax/`): a package could
//! declare its grammar, its queries, its recovery policy — but not
//! the conformance corpus the plan's §11.1.2 gives every grammar
//! (*"Corpus tests: per-pack `corpus/` with expected trees …"*), and
//! the CLI's grammar commands demanded explicit documents (`test-all`
//! refuses with *"no corpus documents given"* when `FILES` is empty).
//! This suite pins the seam data: `corpus/` is discovered sorted by
//! file name for determinism, every regular file in the directory is
//! corpus surface (the format belongs to the consumer — the harness's
//! `=== name` / `tolerated N` / `---` format, issue 017), the raw text
//! rides verbatim for the CLI to parse, and a missing directory is an
//! empty corpus (a package without one loads unchanged).

use std::fs;
use std::sync::atomic::{AtomicUsize, Ordering};

use gir_syntax::{load_package, package::PackageCorpus};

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

/// Write `files` into a fresh unique package directory under the OS
/// temp dir and return its path. Entries whose name starts with
/// `corpus/` are written into the package's `corpus/` directory.
fn package_dir(files: &[(&str, &str)]) -> std::path::PathBuf {
    let id = FIXTURE_ID.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "syntact-package-corpus-test-{}-{}",
        std::process::id(),
        id
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("temp package root");
    for (name, text) in files {
        let path = dir.join(name);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("nested dir");
        }
        fs::write(&path, text).expect("package file write");
    }
    dir
}

/// The two required §5.2 files plus the grammar's tokens (the fixture
/// every corpus test extends).
const PACKAGE_FILES: [(&str, &str); 3] = [
    ("manifest.kdl", MANIFEST_KDL),
    ("grammar.kdl", GRAMMAR_KDL),
    ("tokens.kdl", TOKENS_KDL),
];

#[test]
fn corpus_files_are_discovered_sorted_with_verbatim_text() {
    let dir = package_dir(&[
        PACKAGE_FILES[0],
        PACKAGE_FILES[1],
        PACKAGE_FILES[2],
        // Two corpus files, written deliberately out of order: the
        // discovery must sort by file name (the queries/ discipline).
        (
            "corpus/objects.corpus",
            "=== valid object\ntolerated 0\n---\n{\"name\": \"syntact\"}\n",
        ),
        (
            "corpus/arrays.corpus",
            "=== valid array\ntolerated 0\n---\n[1, 2, 3]\n",
        ),
    ]);
    let package = load_package(&dir).expect("the §5.2 package loads");

    // §5.2's corpus/ anatomy: every regular file in the directory is
    // corpus surface, discovered in file-name order.
    let names: Vec<&str> = package
        .corpus
        .iter()
        .map(|file| file.name.as_str())
        .collect();
    assert_eq!(names, vec!["arrays.corpus", "objects.corpus"]);

    // The raw text rides verbatim — the format is the consumer's
    // (the harness's corpus format), the loader is discovery only.
    assert_eq!(
        package.corpus[1].text,
        "=== valid object\ntolerated 0\n---\n{\"name\": \"syntact\"}\n"
    );
    assert_eq!(package.corpus[0].name, "arrays.corpus");
    assert_eq!(
        package.corpus[0].text,
        "=== valid array\ntolerated 0\n---\n[1, 2, 3]\n"
    );
}

#[test]
fn a_missing_corpus_directory_is_an_empty_corpus() {
    let dir = package_dir(&PACKAGE_FILES);
    let package = load_package(&dir).expect("the §5.2 package loads");
    assert!(
        package.corpus.is_empty(),
        "a package without corpus/ loads unchanged"
    );
}

#[test]
fn nested_directories_are_not_corpus_files() {
    let dir = package_dir(&[
        PACKAGE_FILES[0],
        PACKAGE_FILES[1],
        PACKAGE_FILES[2],
        // A subdirectory is structure, not a corpus file: discovery
        // takes regular files only (read_dir entries that are dirs
        // are skipped, so a nested layout cannot poison the list).
        ("corpus/nested/more.corpus", "=== ignored\n---\nx\n"),
        ("corpus/kept.corpus", "=== kept\n---\n{}\n"),
    ]);
    let package = load_package(&dir).expect("the §5.2 package loads");
    let names: Vec<&str> = package
        .corpus
        .iter()
        .map(|file| file.name.as_str())
        .collect();
    assert_eq!(names, vec!["kept.corpus"]);
}

#[test]
fn corpus_discovery_does_not_disturb_the_document_layers() {
    // The corpus/ directory is package data beside the grammar
    // surface: the merged document, the layout rows, and the queries
    // discovery are unchanged by its presence (one load with, one
    // without — same layout, same IR).
    let with = package_dir(&[
        PACKAGE_FILES[0],
        PACKAGE_FILES[1],
        PACKAGE_FILES[2],
        (
            "corpus/pairs.corpus",
            "=== pairs\ntolerated 0\n---\n{\"a\": 1}\n",
        ),
    ]);
    let without = package_dir(&PACKAGE_FILES);
    let loaded_with = load_package(&with).expect("package with corpus");
    let loaded_without = load_package(&without).expect("package without corpus");

    assert_eq!(loaded_with.layout, loaded_without.layout);
    assert_eq!(loaded_with.queries, loaded_without.queries);
    assert_eq!(
        loaded_with.to_grammar().expect("with lowers"),
        loaded_without.to_grammar().expect("without lowers"),
    );
    // The corpus rows are the only difference, and they are the
    // documented type.
    assert_eq!(loaded_with.corpus.len(), 1);
    let corpus: &PackageCorpus = &loaded_with.corpus[0];
    assert_eq!(corpus.name, "pairs.corpus");
    assert_eq!(corpus.text, "=== pairs\ntolerated 0\n---\n{\"a\": 1}\n");
}
