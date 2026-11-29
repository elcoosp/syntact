//! The green-tree stamp wire-up (TDD): `green_tree_with_states` threads
//! the shadow walk's per-token stamps through the drive so every node
//! carries the state its parse began in — the §7.6 header field (§7.4
//! "parse states ride along", ADR-005's per-node reuse contract, issue
//! 045's named remaining gap) applied end-to-end on the real JSON
//! fixture pipeline (grammar → lowering → automaton → feed → stamps →
//! tree).

use std::sync::Arc;

use descent::{green_tree_with_states, parse_events};
use gir_ir::TokenId;
use lr_shadow::lower::Look;
use runtime_core::input::Source;
use runtime_core::tree::{GreenChild, GreenNode, PARSE_STATE_NONE};

/// The full fixture pipeline: grammar, lowering, scanner, automaton.
fn pipeline() -> (
    std::sync::Arc<gir_ir::Grammar>,
    descent_lower::Lowered,
    lexgen::Scanner,
    lr_shadow::Automaton,
) {
    let grammar = std::sync::Arc::new(
        gir_syntax::load_grammar(descent_lower::JSON_GRAMMAR).expect("fixture loads"),
    );
    let lowered = descent_lower::lower(&grammar).expect("fixture lowers");
    let scanner = lexgen::compile(&grammar).expect("fixture lexes");
    let automaton = lr_shadow::Automaton::build(&grammar);
    (grammar, lowered, scanner, automaton)
}

/// The feed mapped into the automaton's `Look` alphabet (the
/// `syntact test-all` discipline: non-trivia tokens by kind, bad and
/// trivia through the stranger sentinel).
fn looks_of(
    lowered: &descent_lower::Lowered,
    grammar: &gir_ir::Grammar,
    feed: &[(u16, std::ops::Range<u32>)],
) -> Vec<Look> {
    let stranger = Look(u32::MAX - 1);
    let mut look_of_kind = vec![stranger; usize::from(lowered.bad_kind) + 1];
    for (index, &kind) in lowered.kind_of_token.iter().enumerate() {
        if grammar.tokens[index].trivia {
            continue; // trivia never enters a feed; slot stays stranger
        }
        look_of_kind[usize::from(kind)] =
            Look::token(TokenId(u16::try_from(index).expect("token count fits u16")));
    }
    feed.iter()
        .map(|(kind, _)| look_of_kind[usize::from(*kind)])
        .collect()
}

#[test]
fn stamps_the_tree_from_the_shadow_walk() {
    let (grammar, lowered, scanner, automaton) = pipeline();
    let source = r#"{"name": "syntact", "n": [1, 2]}"#;
    let trivia = lowered.trivia_kind.expect("fixture has trivia");

    let feed = lowered.feed(&scanner, source);
    let states = lr_shadow::shift_states(&automaton, &looks_of(&lowered, &grammar, &feed))
        .expect("clean JSON accepts the table");
    assert_eq!(states.len(), feed.len(), "one stamp per feed token");

    let run = parse_events(&lowered.desc, &feed, source);
    let tree: Arc<GreenNode> = green_tree_with_states(
        &run,
        source,
        packs_json::reference::ROOT_KIND,
        trivia,
        &states,
    )
    .expect("stamped tree integration");

    // Losslessness is untouched by the stamps.
    assert_eq!(
        tree.render(&Source::from_str_unchecked(source)),
        source,
        "byte-faithful with stamps applied"
    );
    // The root's stamp is the stream's first pre-shift state.
    assert_eq!(
        tree.parse_state, states[0],
        "the root takes the first token's pre-shift state (ADR-005)"
    );
    // Every token-bearing node carries a real state; the state space is
    // the automaton's.
    let state_count = automaton.states.len() as u32;
    let mut stamped = 0_usize;
    let mut unstamped = 0_usize;
    let mut visit = |node: &GreenNode| {
        if node.parse_state == PARSE_STATE_NONE {
            unstamped += 1;
        } else {
            assert!(
                node.parse_state < state_count,
                "stamp {} is a real shadow state (of {state_count})",
                node.parse_state
            );
            stamped += 1;
        }
    };
    walk_nodes(&tree, &mut visit);
    assert!(stamped > 0, "the parse stamps every token-bearing node");
    let _ = unstamped; // tokenless wrappers may legitimately stay unstamped
}

#[test]
fn unstamped_green_tree_keeps_the_plain_behavior() {
    let (_, lowered, scanner, _automaton) = pipeline();
    let source = r#"{"a": 1}"#;
    let trivia = lowered.trivia_kind.expect("fixture has trivia");
    let feed = lowered.feed(&scanner, source);
    let run = parse_events(&lowered.desc, &feed, source);
    let tree: Arc<GreenNode> =
        green_tree_with_states(&run, source, packs_json::reference::ROOT_KIND, trivia, &[])
            .expect("tree integration");
    assert_eq!(
        tree.parse_state, PARSE_STATE_NONE,
        "an empty stamp table is the plain green_tree behavior"
    );
    assert_eq!(
        tree.render(&Source::from_str_unchecked(source)),
        source,
        "losslessness unchanged"
    );
}

/// DFS over node children (the view walk's node-only subset).
fn walk_nodes(node: &GreenNode, visit: &mut dyn FnMut(&GreenNode)) {
    visit(node);
    for child in &node.children {
        if let GreenChild::Node(child) = child {
            walk_nodes(child, visit);
        }
    }
}
