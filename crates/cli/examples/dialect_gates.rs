//! Example: the dialect gates — roadmap §5.4 row 6's
//! *"`@dialect(name)` gates | all passes | single dialect"* with §5.2's
//! manifest (*"manifest.kdl … metadata, capabilities, opt-level,
//! dialects"*) as the declaration half.
//!
//! The `language` node's `dialects=…` key is this codebase's manifest
//! line; the rule key `dialect="lts"` is the gate. The selection seam
//! ([`descent_lower::lower_selected`]) is the funnel all the passes
//! share: the descriptor program it builds is what the interpreter runs
//! and what the codegen emitter consumes, so one selection shapes every
//! consumer. This example lowers one grammar two ways — the `core`
//! dialect alone and `core+lts` — and parses the same ternary-form
//! input under both: clean under the selection that admits the gated
//! rule, error regions under the one that does not, both byte-faithful
//! (the losslessness invariant holds either way).
//!
//! Run: `cargo run -p cli --example dialect_gates`

use std::sync::Arc;

use descent::green_tree;
use runtime_core::input::Source;
use runtime_core::tree::GreenNode;

/// The dialect fixture: the classic ternary extension (heads `{(}` vs
/// `{id}` keep the choice LL(1)-clean under both selections).
const GRAMMAR: &str = r#"
language "d" version="1.0.0" extension="d" dialects="core,lts"

tokens {
    id     kind=re "[a-z]+" node="true"
    lparen kind=lit "("
    rparen kind=lit ")"
    q      kind=lit "?"
    colon  kind=lit ":"
    ws     kind=re "[ \t\r\n]+" trivia="true"
}

grammar {
    expr    node="true" kind=alt ternary primary
    ternary node="true" dialect="lts" kind=seq lparen expr q expr colon expr rparen
    primary node="true" kind=seq id
}
"#;

/// Parse a source under a lowered program (the `json_parity.rs`
/// driver): lexgen scan → clean feed → engine → wrapped tree.
fn parse_under(
    lowered: &descent_lower::Lowered,
    grammar: &gir_ir::Grammar,
    source_text: &str,
) -> (Arc<GreenNode>, usize) {
    let scanner = lexgen::compile(grammar).expect("fixture lexes");
    let tokens = lowered.feed(&scanner, source_text);
    let run = descent::parse_events(&lowered.desc, &tokens, source_text);
    let tree = green_tree(
        &run,
        source_text,
        packs_json::reference::ROOT_KIND,
        lowered.trivia_kind.expect("fixture has trivia"),
    )
    .expect("tree integration never fails structurally");
    (tree, run.errors)
}

fn main() {
    // The annotation half: surface → IR (the declared set + the gate).
    let grammar = gir_syntax::load_grammar(GRAMMAR).expect("grammar loads");
    println!(
        "declared dialects: {:?}; gated rules: {}",
        grammar.dialects,
        grammar
            .rules
            .iter()
            .filter(|rule| rule.dialect.is_some())
            .count()
    );

    // The selection half: one grammar, two programs.
    let core = descent_lower::lower_selected(&grammar, &["core".to_owned()])
        .expect("core selection lowers");
    let lts = descent_lower::lower_selected(&grammar, &["core".to_owned(), "lts".to_owned()])
        .expect("lts selection lowers");
    println!(
        "descriptor rules: core = {}, core+lts = {} (the gated rule exists only in the admitting program)",
        core.desc.rules.len(),
        lts.desc.rules.len()
    );

    // The behavioral half: the same input, two shapes.
    let plain = "alpha";
    let extended = "( alpha ? beta : alpha )";
    for (label, lowered) in [("core", &core), ("core+lts", &lts)] {
        for (input_name, input) in [("plain", plain), ("ternary form", extended)] {
            let (tree, errors) = parse_under(lowered, &grammar, input);
            let source = Source::from_str_unchecked(input);
            println!(
                "--- {label} / {input_name}: errors = {errors}, lossless = {}",
                tree.render(&source) == input
            );
        }
    }
}
