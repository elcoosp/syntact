//! The emitted crate's PGO pipeline (TDD): roadmap §6.1 pass 13 —
//! "PGO wiring: instrument profile corpus, emit `cargo pgo` scripts,
//! merge profiles" — carried into the generated parser crate.
//!
//! Plan lines pinned:
//! - docs/architecture-and-roadmap.md §6.1 pass 13 (the pipeline row);
//! - §12.3 P1 gate: "PGO wired and measured" / ADR-014: "PGO/BOLT/LTO
//!   pipeline live from the first generated parser";
//! - issues/done/045-codegen-descent-emission.md, "Remaining gaps (named,
//!   not done)": "**PGO** — the emitted crate is not PGO-instrumented
//!   (roadmap §6.1 pass 13); the perf numbers above are unprofiled
//!   release builds."
//!
//! The emitter ships the pipeline as two artifacts inside the crate
//! (`pgo/manifest.kdl`, `pgo/pgo.sh`), mirroring the `syntact pgo`
//! command's shapes for the pack target: instrument → train → merge →
//! use, the train phase driving the crate's own test suite (every
//! parsing test — the consumer's parity corpus, as the issue-045 gate
//! appends — exercises the generated `parse`/`parse_events` under
//! instrumentation, so the profile lands on the real parse path; the
//! `cli::pgo` "no separate training harness" philosophy, adapted to a
//! library crate with no binary). Byte-stable emission (ADR-013) and
//! shell-clean syntax are gated here; the artifacts' presence inside the
//! emitted tree is gated by the integration gate
//! (`emitted_crate_compiles.rs`).

use std::path::{Path, PathBuf};
use std::process::Command;

use codegen_rust::emit_crate;
use descent_lower::{JSON_GRAMMAR, lower};
use gir_syntax::load_grammar;

/// The emitted crate's package name (the emitter's `cargo_toml` pins it).
const PACKAGE: &str = "syntact_generated";

fn emitted() -> codegen_rust::EmittedCrate {
    let grammar = load_grammar(JSON_GRAMMAR).expect("fixture loads");
    let lowered = lower(&grammar).expect("fixture lowers");
    let scanner = lexgen::compile(&grammar).expect("fixture lexes");
    emit_crate(&lowered, &scanner, "json", "1.0.0").expect("emits")
}

#[test]
fn emitted_crate_ships_the_pgo_pipeline_artifacts() {
    let crate_ = emitted();
    let manifest = crate_
        .file("pgo/manifest.kdl")
        .expect("the pass-13 manifest ships in the emitted crate");
    let script = crate_
        .file("pgo/pgo.sh")
        .expect("the pass-13 script ships in the emitted crate");

    // The manifest is the data of record: crate, profile dir, profdata,
    // and the four phases in execution order.
    for expected in [
        PACKAGE,
        "profile-dir \"pgo/profiles\"",
        &format!("profdata \"{PACKAGE}.profdata\""),
        "phase \"instrument\"",
        "phase \"train\"",
        "phase \"merge\"",
        "phase \"use\"",
    ] {
        assert!(manifest.contains(expected), "manifest pins `{expected}`");
    }

    // The script runs the cargo/LLVM steps: an instrumented build, the
    // train phase driving the crate's own tests under the SAME flags,
    // the profdata merge with the llvm-tools guard, and the profile-use
    // rebuild.
    for expected in [
        "#!/bin/sh",
        "RUSTFLAGS=\"-Cprofile-generate=pgo/profiles\" cargo build --release --tests",
        "RUSTFLAGS=\"-Cprofile-generate=pgo/profiles\" cargo test --release",
        "llvm-profdata merge",
        &format!("-Cprofile-use={PACKAGE}.profdata"),
    ] {
        assert!(script.contains(expected), "script pins `{expected}`");
    }
    assert!(
        !script.contains("cargo bench"),
        "no bench phase: the emitted crate registers no criterion suite \
         (the `cli::pgo` precedent — a target without a suite plans the four \
         profile phases without a bench phase instead of a script that \
         cannot run)"
    );
}

#[test]
fn emitted_pgo_artifacts_are_byte_stable() {
    let first = emitted();
    let second = emitted();
    assert_eq!(
        first.file("pgo/manifest.kdl"),
        second.file("pgo/manifest.kdl"),
        "ADR-013: identical grammars emit byte-identical artifacts"
    );
    assert_eq!(first.file("pgo/pgo.sh"), second.file("pgo/pgo.sh"));
    // No timestamps or run-dependent text anywhere in the artifacts.
    let manifest = first.file("pgo/manifest.kdl").expect("manifest");
    assert!(!manifest.contains("generated at"), "no timestamps");
}

#[test]
fn emitted_pgo_script_parses_as_shell() {
    // The script is a deliverable a consumer runs from the crate root —
    // its syntax must be clean before it ships (`sh -n`: parse only).
    let crate_ = emitted();
    let script = crate_.file("pgo/pgo.sh").expect("script");
    let dir = std::env::temp_dir().join(format!("syntact-pgo-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join("pgo.sh");
    std::fs::write(&path, script).expect("write script");
    let status = Command::new("sh")
        .arg("-n")
        .arg(&path)
        .status()
        .expect("sh exists");
    let _ = std::fs::remove_dir_all(dir);
    assert!(
        status.success(),
        "the emitted pgo.sh must parse as POSIX shell"
    );
}

/// Where the integration gate emits (`target/codegen/json`).
fn codegen_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .map_or_else(|| PathBuf::from("."), Path::to_path_buf)
        .join("target/codegen/json")
}

#[test]
fn emitted_pgo_artifacts_reach_the_emitted_tree() {
    // The integration gate writes every emitted file into
    // `target/codegen/json/` — the pipeline must land there too (the
    // pass-13 artifacts are part of the crate, not a side channel).
    let dir = codegen_dir();
    if !dir.join("Cargo.toml").exists() {
        // The compile gate emits lazily (and may be CI-skipped); run it
        // here by writing the crate exactly like the gate does.
        for file in &emitted().files {
            let path = dir.join(&file.path);
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).expect("dirs");
            }
            std::fs::write(&path, &file.contents).expect("write emitted file");
        }
    }
    assert!(
        dir.join("pgo/manifest.kdl").is_file(),
        "manifest.kdl lands in the emitted crate tree"
    );
    assert!(
        dir.join("pgo/pgo.sh").is_file(),
        "pgo.sh lands in the emitted crate tree"
    );
}
