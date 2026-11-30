//! Example: the `cold="true"` rule annotation — roadmap §5.4 row 5's
//! *"`@cold` on rules | codegen (function placement, `#[cold])` |
//! error paths auto-cold"*, with §2.1's OXC discipline (*"Every error
//! path annotated `#[cold]`"*) as the default-inference column.
//!
//! The walk: annotate one rule, emit a standalone parser crate through
//! `codegen_rust::emit_crate`, and read the placement back off the
//! emitted source — the annotated rule's `fn rule_<n>` carries
//! `#[cold]`, the un-annotated rules stay warm, and the recovery
//! functions (`recover`/`recover_step`) are cold in every emission
//! with no annotation at all. The interpreter-side (`descent::Engine`)
//! recovery paths carry the same attribute, so the annotation and the
//! auto-cold default hold on both execution sides.
//!
//! Run: `cargo run -p cli --example cold_rules`

use codegen_rust::emit_crate;
use descent_lower::lower;
use gir_syntax::load_grammar;
use lexgen::compile as lex_compile;

/// `group` is the cold rule; `outer` and `inner` stay warm.
const GRAMMAR: &str = r#"
language "s" version="1.0.0" extension="s"

tokens {
    open  kind=lit "("
    close kind=lit ")"
    x     kind=lit "x"
    end   kind=lit "$"
    ws    kind=re "[ \t\r\n]+" trivia="true"
}

grammar {
    outer node="true" kind=seq group end
    group node="true" cold="true" kind=seq open inner close
    inner node="true" kind=alt x group
}
"#;

/// Print every `#[cold]` site in the emitted parser with the function
/// it places.
fn cold_sites(parser: &str) -> Vec<String> {
    let mut sites = Vec::new();
    let mut lines = parser.lines().peekable();
    while let Some(line) = lines.next() {
        if line.trim() == "#[cold]" {
            if let Some(next) = lines.peek() {
                sites.push(next.trim().to_owned());
            }
        }
    }
    sites
}

fn main() {
    let grammar = load_grammar(GRAMMAR).expect("grammar loads");
    let lowered = lower(&grammar).expect("grammar lowers");
    let scanner = lex_compile(&grammar).expect("grammar lexes");
    let cold_rules: Vec<_> = lowered
        .cold_of_rule
        .iter()
        .enumerate()
        .filter(|(_, cold)| **cold)
        .map(|(index, _)| format!("rule_{index}"))
        .collect();
    println!("grammar `s`: cold rules (desc order) = {cold_rules:?}");

    let emitted = emit_crate(&lowered, &scanner, "s", "1.0.0").expect("emits");
    let parser = emitted.file("src/parser.rs").expect("parser emitted");
    println!(
        "emitted parser: {} `#[cold]` sites:",
        cold_sites(parser).len()
    );
    for site in cold_sites(parser) {
        println!("  {site}");
    }

    // The interpreter side carries the same auto-cold discipline (the
    // emitted parser mirrors `descent::Engine` line for line).
    println!("interpreter: descent::Engine::recover / recover_step are #[cold] (§2.1 error paths)");
}
