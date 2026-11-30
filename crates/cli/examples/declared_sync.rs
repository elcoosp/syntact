//! Example: declared recovery sync sets — roadmap §5.4 row 2's
//! *"`@sync [..]`, `@wrap_error`, `insert=[..]` | recovery synthesis |
//! FOLLOW-based sync + cost table defaults"* and §5.3's per-rule
//! `recovery { pair_list { sync=[","] … } }` shape.
//!
//! The inference half shipped with issues 016/026: `descent_lower`
//! derives each rule's stop set from the FOLLOW fixpoint. The declared
//! half is the surface key `sync="tok,…"`, which lowers into
//! [`gir_ir::Rule::sync`] and — when non-empty — wins over the
//! inference. This example builds one grammar twice (with and without
//! the declaration) and runs the same malformed document through the
//! engine: under the narrow declared set the offending `$` is placeable
//! garbage (junk-bumped inside the rule that declared the set), while
//! under the inferred set it is a sync site (the rule closes with a
//! missing marker and the enclosing rule consumes it as its own
//! token). Same lossless run either way — only the recovery placement
//! moves, which is exactly the control the annotation hands the
//! grammar author.
//!
//! Run: `cargo run -p cli --example declared_sync`

use descent::{green_tree, parse_events};
use descent_lower::{Lowered, lower};
use gir_ir::Grammar;
use gir_syntax::load_grammar;
use lexgen::compile;
use runtime_core::events::Event;
use runtime_core::input::Source;

/// One grammar, two ways: `group` declares `sync="close"` in
/// [`DECLARED`]; [`PLAIN`] is the identical grammar without the key.
/// The FOLLOW fixpoint for `group` also contains `$` (group sits
/// before `end` in `outer`), so the declaration is strictly narrower
/// than the inference.
const DECLARED: &str = r#"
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
    group node="true" sync="close" kind=seq open inner close
    inner node="true" kind=alt x group
}
"#;

const PLAIN: &str = r#"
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
    group node="true" kind=seq open inner close
    inner node="true" kind=alt x group
}
"#;

/// The malformed document: `$` appears where `group` wants `close`.
const MALFORMED: &str = "( x $";

/// The `group` rule's stop set, rendered through the grammar's own
/// token names: the declared list wins when present, else the FOLLOW
/// inference (what `descent_lower::sync_set` consumes).
fn group_sync_display(grammar: &Grammar, lowered: &Lowered) -> String {
    let group = &grammar.rules[1];
    let names: Vec<String> = if group.sync.is_empty() {
        let index = lowered
            .desc
            .rules
            .iter()
            .position(|rule| Some(rule.node_kind) == lowered.kind_of_rule[1])
            .expect("group has a descriptor");
        lowered.desc.rules[index]
            .sync
            .iter()
            .map(|kind| kind_name(grammar, lowered, *kind))
            .collect()
    } else {
        group
            .sync
            .iter()
            .map(|id| {
                grammar
                    .interner
                    .lookup(grammar.tokens[usize::from(id.0)].name)
                    .to_owned()
            })
            .collect()
    };
    if group.sync.is_empty() {
        format!("inferred (FOLLOW): {names:?}")
    } else {
        format!("declared: {names:?}")
    }
}

/// Reverse-map a feed kind to a display name via the lowered kind
/// table (literal tokens spell themselves, regex tokens show their
/// declared name).
fn kind_name(grammar: &Grammar, lowered: &Lowered, kind: u16) -> String {
    for token in &grammar.tokens {
        if lowered.kind_of_token[usize::from(token.id.0)] == kind {
            return match &token.pattern {
                gir_ir::TokenPattern::Lit { text } => text.clone(),
                gir_ir::TokenPattern::Re { .. } => grammar.interner.lookup(token.name).to_owned(),
            };
        }
    }
    format!("kind{kind}")
}

/// Which rule the `$` token ended up parsing inside: the event
/// stream's Start/Finish stack at the token event whose clean range
/// covers offset 4 (`$`). Under the declared set that is `group`
/// (junk-bumped); under the inference it is `outer` (group closed with
/// a missing marker, `outer` consumed `$` as its `end`).
fn junk_enclosure(run: &descent::Run, group_kind: u16) -> String {
    let mut stack: Vec<u16> = Vec::new();
    let mut token_index = 0_usize;
    for event in &run.events {
        match event {
            Event::Start { kind, .. } => stack.push(*kind),
            Event::Finish => {
                stack.pop();
            }
            Event::Token { .. } => {
                if let Some((_, range)) = run.tokens.get(token_index) {
                    if range.contains(&4) {
                        let names: Vec<String> = stack
                            .iter()
                            .map(|kind| {
                                if *kind == group_kind {
                                    "group".to_owned()
                                } else if *kind == runtime_core::ERROR_KIND {
                                    "ERROR".to_owned()
                                } else {
                                    format!("kind{kind}")
                                }
                            })
                            .collect();
                        return names.join(" > ");
                    }
                }
                token_index += 1;
            }
            Event::Error { .. } => {}
        }
    }
    "none".to_owned()
}

fn main() {
    for (label, text) in [
        ("declared sync=\"close\"", DECLARED),
        ("inferred (no key)", PLAIN),
    ] {
        let grammar = load_grammar(text).expect("grammar loads");
        let lowered = lower(&grammar).expect("grammar lowers");
        let scanner = compile(&grammar).expect("grammar lexes");
        println!("--- {label} ---");
        println!(
            "  group stop set: {}",
            group_sync_display(&grammar, &lowered)
        );

        let feed = lowered.feed(&scanner, MALFORMED);
        let run = parse_events(&lowered.desc, &feed, MALFORMED);
        let group_kind = lowered.kind_of_rule[1].expect("group is a node rule");
        println!("  malformed input: {MALFORMED:?} — errors: {}", run.errors);
        for site in &run.error_sites {
            println!(
                "    error site: provenance={:?} at_eof={}",
                site.provenance, site.at_eof,
            );
        }
        println!(
            "    recovery: `$` handled inside: {}",
            junk_enclosure(&run, group_kind)
        );
        let trivia_kind = lowered.trivia_kind.expect("fixture declares trivia");
        let tree = green_tree(&run, MALFORMED, lowered.bad_kind + 1, trivia_kind)
            .expect("tree integration never fails structurally");
        println!(
            "  tree: render={} bytes (byte-faithful), error_cost={}",
            tree.render(&Source::from_str_unchecked(MALFORMED)).len(),
            tree.error_cost,
        );
        println!();
    }
}
