//! The §5.2 package layout TDD: the multi-file `.gir` package directory
//! (roadmap §5.2, *"Package layout (v2)"*).
//!
//! Plan line pinned (§5.2): *"mylang.gir/ … manifest.kdl — metadata,
//! capabilities, opt-level, dialects; grammar.kdl — syntax rules;
//! tokens.kdl — tokens, literals, keywords, trivia policy; scanner.kdl
//! — lexical modes, indentation, templates, externals; recovery.kdl —
//! sync sets, repair costs, missing-token policy; incremental.kdl —
//! reuse boundaries, context keys, margins; indexing.kdl —
//! structural-index scope (opt-in, ADR-011)"*.
//!
//! Before this suite the loader accepted one KDL document per load
//! (`crates/gir-syntax/src/loader.rs` walks a single `KdlDocument`; no
//! `read_dir` exists anywhere under `crates/`): the §5.2 package
//! anatomy — a directory whose sections are split across files, with a
//! `manifest.kdl` carrying the metadata the `language` node maps today
//! — had no loader at all. This suite pins the seam: the package
//! directory loads into the same surface document an equivalent
//! single-file load produces (the manifest's own fields ride
//! alongside), the manifest's identity is enforced against the
//! `language` node, its dialects extend the declared set, and the
//! per-file section discipline follows §5.2's file comments.

use std::fs;
use std::path::PathBuf;

use gir_syntax::{OptLevel, PackageError, PackageWarning, load, load_package};

/// A minimal JSON grammar, split the way §5.2's layout splits it: the
/// `language` metadata stays on `grammar.kdl` beside the rules (the
/// canonical fixture's shape, `crates/cli/tests/cli.rs`), the tokens
/// move to `tokens.kdl`.
const GRAMMAR_KDL: &str = r#"language "json" version="1.0.0" extension="json"

grammar {
    value      kind=alt object array string number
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

/// `manifest.kdl` per §5.2's comment: metadata, capabilities,
/// opt-level, dialects.
const MANIFEST_KDL: &str = "manifest \"json\" version=\"1.0.0\" opt-level=\"o1\" capabilities=\"parse,validate\" dialects=\"core\"\n";

/// Per-call unique directory suffix (tests run in parallel; two
/// fixtures with the same shape must not collide).
static FIXTURE_ID: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Write `files` into a fresh unique directory under the OS temp dir
/// and return its path. Each write is one §5.2 package file.
fn package_dir(files: &[(&str, &str)]) -> PathBuf {
    let id = FIXTURE_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "syntact-package-test-{}-{}",
        std::process::id(),
        id
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("temp package root");
    for (name, text) in files {
        fs::write(dir.join(name), text).expect("package file write");
    }
    dir
}

/// The equivalent single-document text: the package's sections merged
/// in §5.2's listing order (manifest dropped — it is the package
/// layer's metadata, not a grammar section) and the manifest's
/// `dialects` inlined onto the `language` node (§5.4 row 6's mapping —
/// the two spellings lower to the same IR). `GRAMMAR_KDL` carries the
/// `language` node, so the merged document starts there.
fn single_document() -> String {
    let grammar = GRAMMAR_KDL.replace(
        "language \"json\" version=\"1.0.0\" extension=\"json\"",
        "language \"json\" version=\"1.0.0\" extension=\"json\" dialects=\"core\"",
    );
    format!("{grammar}\n{TOKENS_KDL}")
}

#[test]
fn a_package_directory_loads_to_the_same_ir_as_its_single_document() {
    let dir = package_dir(&[
        ("manifest.kdl", MANIFEST_KDL),
        ("grammar.kdl", GRAMMAR_KDL),
        ("tokens.kdl", TOKENS_KDL),
    ]);
    let package = load_package(&dir).expect("the §5.2 package loads");

    // The manifest fields land with their §5.2 meanings.
    assert_eq!(package.manifest.name, "json");
    assert_eq!(package.manifest.version, "1.0.0");
    assert_eq!(package.manifest.opt_level, OptLevel::O1);
    assert_eq!(package.manifest.capabilities, vec!["parse", "validate"]);
    assert_eq!(package.manifest.dialects, vec!["core"]);

    // The grammar half is the same surface an equivalent single-file
    // load produces: the package seam is structure, not a new dialect.
    // (The merged text normalizes blank lines, so spans shift — the
    // names and the span-free IR are the parity contract.)
    let single = load(&single_document()).expect("single-document equivalent");
    let package_tokens: Vec<&str> = package.doc.tokens.iter().map(|t| t.name.as_str()).collect();
    let single_tokens: Vec<&str> = single.tokens.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(package_tokens, single_tokens);
    let package_rules: Vec<&str> = package.doc.rules.iter().map(|r| r.name.as_str()).collect();
    let single_rules: Vec<&str> = single.rules.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(package_rules, single_rules);
    assert_eq!(package.doc.language.extensions, single.language.extensions);
    assert_eq!(
        package.doc.to_grammar().expect("package lowers"),
        single.to_grammar().expect("single lowers")
    );

    // §5.2's provenance: one layout row per loaded file, in the
    // roadmap's listing order.
    let roles: Vec<&str> = package
        .layout
        .iter()
        .map(|file| file.role.file_name())
        .collect();
    assert_eq!(roles, vec!["manifest.kdl", "grammar.kdl", "tokens.kdl"]);
    assert_eq!(package.layout[1].sections, vec!["language", "grammar"]);
    assert_eq!(package.layout[2].sections, vec!["tokens"]);
}

#[test]
fn the_manifest_dialects_extend_the_language_set() {
    // §5.2 puts `dialects` on the manifest; §5.4 row 6 keeps them on
    // the `language` node (the codebase's mapping, dialect_gates.rs).
    // A package may declare them in both places: the manifest's set
    // extends the language node's, manifest order first, duplicates
    // collapse on the first occurrence.
    let grammar = GRAMMAR_KDL.replace(
        "language \"json\" version=\"1.0.0\" extension=\"json\"",
        "language \"json\" version=\"1.0.0\" extension=\"json\" dialects=\"core,lts\"",
    );
    let manifest = MANIFEST_KDL.replace("dialects=\"core\"", "dialects=\"lts,gql\"");
    let dir = package_dir(&[
        ("manifest.kdl", &manifest),
        ("grammar.kdl", &grammar),
        ("tokens.kdl", TOKENS_KDL),
    ]);
    let package = load_package(&dir).expect("the package loads");
    assert_eq!(package.doc.language.dialects, vec!["lts", "gql", "core"]);
}

#[test]
fn a_package_without_a_manifest_refuses() {
    let dir = package_dir(&[("grammar.kdl", GRAMMAR_KDL), ("tokens.kdl", TOKENS_KDL)]);
    let error = load_package(&dir).expect_err("manifest.kdl is required");
    let PackageError::MissingFile { role } = error else {
        panic!("wrong refusal: {error:?}");
    };
    assert_eq!(role.file_name(), "manifest.kdl");
    assert!(
        error.to_string().contains("manifest.kdl"),
        "the refusal names the missing file: {error}"
    );
}

#[test]
fn a_package_without_a_grammar_refuses() {
    let dir = package_dir(&[("manifest.kdl", MANIFEST_KDL), ("tokens.kdl", TOKENS_KDL)]);
    let error = load_package(&dir).expect_err("grammar.kdl is required");
    let PackageError::MissingFile { role } = error else {
        panic!("wrong refusal: {error:?}");
    };
    assert_eq!(role.file_name(), "grammar.kdl");
}

#[test]
fn manifest_identity_mismatch_refuses() {
    // The manifest is the package's identity (§5.2's "metadata"): a
    // manifest naming a different language than the grammar's
    // `language` node is a broken package, not a default.
    let manifest = MANIFEST_KDL.replace("manifest \"json\"", "manifest \"toml\"");
    let dir = package_dir(&[
        ("manifest.kdl", &manifest),
        ("grammar.kdl", GRAMMAR_KDL),
        ("tokens.kdl", TOKENS_KDL),
    ]);
    let error = load_package(&dir).expect_err("identity disagrees");
    let PackageError::IdentityMismatch {
        field,
        manifest_value,
        language_value,
    } = error
    else {
        panic!("wrong refusal: {error:?}");
    };
    assert_eq!(field, "name");
    assert_eq!(manifest_value, "toml");
    assert_eq!(language_value, "json");
}

#[test]
fn manifest_version_mismatch_refuses_and_absent_language_version_adopts_the_manifests() {
    let manifest = MANIFEST_KDL.replace("version=\"1.0.0\"", "version=\"2.0.0\"");
    let dir = package_dir(&[
        ("manifest.kdl", &manifest),
        ("grammar.kdl", GRAMMAR_KDL),
        ("tokens.kdl", TOKENS_KDL),
    ]);
    assert!(
        load_package(&dir).is_err(),
        "both versions present, disagreeing"
    );

    // The grammar half without a version adopts the manifest's.
    let grammar = GRAMMAR_KDL.replace("language \"json\" version=\"1.0.0\"", "language \"json\"");
    let dir = package_dir(&[
        ("manifest.kdl", MANIFEST_KDL),
        ("grammar.kdl", &grammar),
        ("tokens.kdl", TOKENS_KDL),
    ]);
    let package = load_package(&dir).expect("the manifest supplies the version");
    assert_eq!(package.doc.language.version, "1.0.0");
}

#[test]
fn opt_level_is_validated_and_defaults_to_o1() {
    // §9.1 row 2: "O1 default". A manifest without `opt-level` gets it.
    let manifest = MANIFEST_KDL.replace(" opt-level=\"o1\"", "");
    let dir = package_dir(&[
        ("manifest.kdl", &manifest),
        ("grammar.kdl", GRAMMAR_KDL),
        ("tokens.kdl", TOKENS_KDL),
    ]);
    let package = load_package(&dir).expect("the package loads");
    assert_eq!(package.manifest.opt_level, OptLevel::O1);

    // Every §7.10 tier name is accepted.
    for (word, level) in [
        ("o0", OptLevel::O0),
        ("o2", OptLevel::O2),
        ("o3", OptLevel::O3),
    ] {
        let manifest = MANIFEST_KDL.replace("opt-level=\"o1\"", &format!("opt-level=\"{word}\""));
        let dir = package_dir(&[
            ("manifest.kdl", &manifest),
            ("grammar.kdl", GRAMMAR_KDL),
            ("tokens.kdl", TOKENS_KDL),
        ]);
        let package = load_package(&dir).expect("tier name accepted");
        assert_eq!(package.manifest.opt_level, level, "{word}");
    }

    // Anything else refuses at the entry.
    let manifest = MANIFEST_KDL.replace("opt-level=\"o1\"", "opt-level=\"fast\"");
    let dir = package_dir(&[
        ("manifest.kdl", &manifest),
        ("grammar.kdl", GRAMMAR_KDL),
        ("tokens.kdl", TOKENS_KDL),
    ]);
    let error = load_package(&dir).expect_err("bad tier");
    assert!(
        error.to_string().contains("opt-level"),
        "the refusal names the property: {error}"
    );
}

#[test]
fn a_known_section_in_the_wrong_file_warns_misplacement() {
    // §5.2's file comments assign each section a home; a `tokens`
    // block inside `grammar.kdl` still loads (the merged-document
    // semantics are unchanged) but the package structure records the
    // misplacement.
    let grammar = format!("{GRAMMAR_KDL}\n{TOKENS_KDL}");
    let dir = package_dir(&[("manifest.kdl", MANIFEST_KDL), ("grammar.kdl", &grammar)]);
    let package = load_package(&dir).expect("the package loads");
    let PackageWarning::MisplacedSection { file, name } = &package.package_warnings[0];
    assert_eq!(*file, "grammar.kdl");
    assert_eq!(name, "tokens");
}

#[test]
fn unknown_sections_in_any_file_stay_forward_compat_warnings() {
    // §5.1 principle 5 rides along: a section the loader does not model
    // is a recorded warning on the merged document, never an abort —
    // here §5.2's `scanner` block plus a future section sharing its
    // file. Files outside §5.2's anatomy are not package surface: the
    // loader reads exactly the seven roadmap files, nothing else.
    let scanner = "scanner {\n    modes stack=\"normal\"\n}\n\nfuture-stuff 1\n";
    let dir = package_dir(&[
        ("manifest.kdl", MANIFEST_KDL),
        ("grammar.kdl", GRAMMAR_KDL),
        ("tokens.kdl", TOKENS_KDL),
        ("scanner.kdl", scanner),
    ]);
    let package = load_package(&dir).expect("the package loads");
    let names: Vec<&str> = package
        .doc
        .warnings
        .iter()
        .map(|warning| match warning {
            gir_syntax::SurfaceWarning::UnknownSection { name, .. } => name.as_str(),
        })
        .collect();
    assert_eq!(names, vec!["scanner", "future-stuff"]);
}

#[test]
fn optional_files_may_be_absent_and_a_non_directory_refuses() {
    // Only `manifest.kdl` + `grammar.kdl` are required; a v0 package
    // may omit the sections it does not use (mirroring the
    // single-document format, where those sections are optional).
    let grammar = "language \"tiny\" version=\"0.1.0\"\n\ntokens {\n    id kind=re \"[a-z]+\"\n}\n\ngrammar {\n    doc kind=seq id\n}\n".to_string();
    let dir = package_dir(&[
        ("manifest.kdl", "manifest \"tiny\" version=\"0.1.0\"\n"),
        ("grammar.kdl", &grammar),
    ]);
    let package = load_package(&dir).expect("the minimal package loads");
    assert_eq!(package.layout.len(), 2);

    // Not a directory: the named refusal, not a panic.
    let file = package_dir(&[("manifest.kdl", MANIFEST_KDL)]).join("manifest.kdl");
    assert!(load_package(&file).is_err());
}
