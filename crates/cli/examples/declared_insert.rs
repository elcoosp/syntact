//! Example: declared insertion sets — roadmap §5.4 row 2's
//! *"`@sync [..]`, `@wrap_error`, `insert=[..]` | recovery synthesis |
//! FOLLOW-based sync + cost table defaults"* and §5.3's per-rule
//! `recovery { value { sync=[…] insert=[true, false, null] } }` shape.
//!
//! The generic missing-marker half shipped with §7.5: a missing
//! mandatory item (EOF, or an enclosing closer the sync set protects)
//! becomes a zero-width `MISSING` sentinel at `prev_token_end`. The
//! declared half is the surface key `insert="tok,…"`, which lowers
//! into [`gir_ir::Rule::insert`] and — when non-empty — wins over the
//! opaque sentinel: the first declared candidate (author order =
//! priority) materializes as a *typed* zero-width token, so the tree
//! carries a missing `true` instead of an untyped gap. This example
//! builds one grammar twice (with and without the declaration) and
//! runs the same malformed document through the engine: the marker's
//! kind, the diagnostics provenance, and the tree's marker node all
//! move together — the control §5.3 hands the grammar author.
//!
//! Run: `cargo run -p cli --example declared_insert`

use std::sync::Arc;

use descent::{Run, green_tree, parse_events};
use descent_lower::{Lowered, lower};
use gir_ir::Grammar;
use gir_syntax::load_grammar;
use lexgen::compile;
use runtime_core::input::Source;
use runtime_core::tree::{GreenChild, GreenNode};

/// One grammar, two ways: `value` declares `insert="kw_true,kw_false"`
/// in [`DECLARED`]; [`PLAIN`] is the identical grammar without the
/// key. The rule consumes its first keyword before the miss, so the
/// recovery fires *inside* the rule (the LL(1) call-site peek lets a
/// never-entered rule close silently — the caller's business).
const DECLARED: &str = r#"
language "s" version="1.0.0" extension="s"

tokens {
    lparen   kind=lit "("
    rparen   kind=lit ")"
    kw_true  kind=lit "true"
    kw_false kind=lit "false"
    ws       kind=re "[ \t\r\n]+" trivia="true"
}

grammar {
    outer node="true" kind=seq lparen value rparen
    value node="true" insert="kw_true,kw_false" kind=seq kw_true kw_false
}
"#;

const PLAIN: &str = r#"
language "s" version="1.0.0" extension="s"

tokens {
    lparen   kind=lit "("
    rparen   kind=lit ")"
    kw_true  kind=lit "true"
    kw_false kind=lit "false"
    ws       kind=re "[ \t\r\n]+" trivia="true"
}

grammar {
    outer node="true" kind=seq lparen value rparen
    value node="true" kind=seq kw_true kw_false
}
"#;

/// The malformed document: `value` consumes `true`, then misses its
/// mandatory `false` before the protected closer.
const MALFORMED: &str = "( true )";

/// The `value` rule's declared insertion candidates, rendered through
/// the grammar's own token names (empty = the generic-marker default).
fn value_insert_display(grammar: &Grammar) -> String {
    let value = &grammar.rules[1];
    if value.insert.is_empty() {
        "none declared (generic MISSING marker)".to_owned()
    } else {
        let names: Vec<&str> = value
            .insert
            .iter()
            .map(|id| {
                grammar
                    .interner
                    .lookup(grammar.tokens[usize::from(id.0)].name)
            })
            .collect();
        format!("declared: {names:?} (first = priority)")
    }
}

/// The zero-width marker in the run's token stream, as a display
/// string: the declared grammar materializes the typed candidate, the
/// plain one the `MISSING` sentinel.
fn marker_display(run: &Run) -> String {
    let Some((kind, range)) = run.tokens.iter().find(|(_, range)| range.is_empty()) else {
        return "none".to_owned();
    };
    if *kind == runtime_core::MISSING_KIND {
        format!("MISSING sentinel at {}", range.start)
    } else {
        format!("typed marker, kind {kind}, at {}", range.start)
    }
}

/// The zero-width token kinds directly under a node in the green tree
/// (the tree-level view of the marker).
fn zero_width_kinds_under(tree: &Arc<GreenNode>, owner: u16) -> Vec<u16> {
    let mut found = Vec::new();
    walk_tree(tree, owner, &mut found);
    found
}

fn walk_tree(tree: &GreenNode, owner: u16, found: &mut Vec<u16>) {
    for child in &tree.children {
        match child {
            GreenChild::Token { kind, text_len } => {
                if tree.kind == owner && *text_len == 0 {
                    found.push(*kind);
                }
            }
            GreenChild::Node(inner) => walk_tree(inner, owner, found),
        }
    }
}

fn main() {
    for (label, text) in [
        ("declared insert=\"kw_true,kw_false\"", DECLARED),
        ("generic (no key)", PLAIN),
    ] {
        let grammar = load_grammar(text).expect("grammar loads");
        let lowered: Lowered = lower(&grammar).expect("grammar lowers");
        let scanner = compile(&grammar).expect("grammar lexes");
        println!("--- {label} ---");
        println!("  value candidates: {}", value_insert_display(&grammar));

        let feed = lowered.feed(&scanner, MALFORMED);
        let run = parse_events(&lowered.desc, &feed, MALFORMED);
        let value_kind = lowered.kind_of_rule[1].expect("value is a node rule");
        println!("  malformed input: {MALFORMED:?} — errors: {}", run.errors);
        for site in &run.error_sites {
            println!(
                "    error site: provenance={:?} at_eof={}",
                site.provenance, site.at_eof,
            );
        }
        println!("  marker token: {}", marker_display(&run));

        let trivia_kind = lowered.trivia_kind.expect("fixture declares trivia");
        let tree: Arc<GreenNode> = green_tree(&run, MALFORMED, lowered.bad_kind + 1, trivia_kind)
            .expect("tree integration never fails structurally");
        println!(
            "  tree: zero-width tokens under value: {:?}, render={} bytes (byte-faithful), error_cost={}",
            zero_width_kinds_under(&tree, value_kind),
            tree.render(&Source::from_str_unchecked(MALFORMED)).len(),
            tree.error_cost,
        );
        println!();
    }
}
