//! Example: the parse-state reuse contract, end to end.
//!
//! The §7.4/ADR-005 seam (issue 045's named remaining gap): the shadow
//! automaton derives per-token parse states off the descent hot path
//! (`lr_shadow::stamp::shift_states`), the drive stamps every green node
//! with the state its parse began in
//! (`descent::green_tree_with_states`), and the reuse engine's state
//! gate refuses reuse when the recorded stamps disagree with a fresh
//! walk (`incremental_edit_with_states` — the §7.7 predicate tree-
//! sitter's reuse engine consumes).
//!
//! Run: `cargo run -p cli --example parse_state_reuse`

fn main() {
    // The JSON fixture pipeline (grammar → lowering → automaton), the
    // same one `syntact build` and `syntact test-all` drive.
    let grammar = gir_syntax::load_grammar(descent_lower::JSON_GRAMMAR).expect("fixture loads");
    let lowered = descent_lower::lower(&grammar).expect("fixture lowers");
    let scanner = lexgen::compile(&grammar).expect("fixture lexes");
    let automaton = lr_shadow::Automaton::build(&grammar);

    // The feed mapped into the automaton's Look alphabet (the
    // `syntact test-all` discipline) — the shadow walk's input.
    let stranger = lr_shadow::lower::Look(u32::MAX - 1);
    let mut look_of_kind = vec![stranger; usize::from(lowered.bad_kind) + 1];
    for (index, &kind) in lowered.kind_of_token.iter().enumerate() {
        if grammar.tokens[index].trivia {
            continue;
        }
        look_of_kind[usize::from(kind)] = lr_shadow::lower::Look::token(gir_ir::TokenId(
            u16::try_from(index).expect("token count fits u16"),
        ));
    }

    let old = r#"{"name": "syntact", "n": [1, 2]}"#;
    let feed = lowered.feed(&scanner, old);
    let looks: Vec<lr_shadow::lower::Look> = feed
        .iter()
        .map(|(kind, _)| look_of_kind[usize::from(*kind)])
        .collect();

    // The §7.4 stamp derivation: one pre-shift state per feed token,
    // off the descent hot path (one walk per document).
    let states = lr_shadow::shift_states(&automaton, &looks).expect("clean JSON accepts");
    println!(
        "feed: {} tokens → {} parse states (states: {})",
        feed.len(),
        states.len(),
        automaton.states.len()
    );

    // The stamped tree: every token-bearing node carries the state its
    // parse began in (§7.6's header field).
    let run = descent::parse_events(&lowered.desc, &feed, old);
    let trivia = lowered.trivia_kind.expect("fixture has trivia");
    let tree = descent::green_tree_with_states(
        &run,
        old,
        packs_json::reference::ROOT_KIND,
        trivia,
        &states,
    )
    .expect("stamped tree integration");
    println!("root parse_state: {}", tree.parse_state);

    // An edit inside the array — the reuse engine splices the damaged
    // margin and the state gate verifies every survivor's stamp against
    // the fresh walk.
    let edit = incremental::Edit::replace(
        old.find("2").expect("fixture number"),
        old.find("2").expect("fixture number") + 1,
        "9",
    );
    let new_source = edit.apply(old);
    let fresh_feed = lowered.feed(&scanner, &new_source);
    let fresh_looks: Vec<lr_shadow::lower::Look> = fresh_feed
        .iter()
        .map(|(kind, _)| look_of_kind[usize::from(*kind)])
        .collect();
    let fresh_states =
        lr_shadow::shift_states(&automaton, &fresh_looks).expect("clean JSON accepts");

    let engine = incremental::Engine {
        lexer: &incremental::engine::ParseLexer {
            parse: move |source: &str| lowered.feed(&scanner, source),
        },
    };
    let outcome = engine.incremental_edit_with_states(
        old,
        &feed,
        &states,
        edit,
        &[(0, 0)], // the fixture's bracket pairs; the gate is stamp-driven here
        &fresh_states,
    );
    println!(
        "edit outcome: hits={} rejections={:?} state_checked={}",
        outcome.stats.fast_path_hits, outcome.rejection, outcome.stats.state_checked_tokens
    );
    println!(
        "spliced stream == fresh walk: {}",
        outcome.tokens == fresh_feed
    );

    // Grammar drift: stamp the NEW source under a DIFFERENT revision —
    // simulated by shifting one fresh state — and the gate refuses the
    // reuse credit.
    let mut drifted = fresh_states.clone();
    drifted[0] += 1;
    let refused = engine.incremental_edit_with_states(
        old,
        &feed,
        &states,
        incremental::Edit::replace(
            old.find("2").expect("fixture number"),
            old.find("2").expect("fixture number") + 1,
            "9",
        ),
        &[(0, 0)],
        &drifted,
    );
    println!("grammar-drift outcome: {:?}", refused.rejection);
}
