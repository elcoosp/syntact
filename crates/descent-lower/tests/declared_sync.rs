//! Declared sync sets through the lowering (roadmap §5.4 row 2 TDD:
//! the carrier half).
//!
//! Plan line pinned: §5.4's annotations row *"`@sync [..]`,
//! `@wrap_error`, `insert=[..]` | recovery synthesis | FOLLOW-based
//! sync + cost table defaults"* — the declared tokens must win over
//! the FOLLOW fixpoint inside [`descent_lower::lower`], and the same
//! grammar without the declaration must keep the inferred set. The
//! consumer half (the engine's junk-vs-marker branch and the emitted
//! parser's identical `recover`) is already pinned by `descent`'s
//! missing-marker and expected-set suites; here the declared set
//! changes which recovery arm fires on the same malformed input.

use std::ops::Range;
use std::sync::Arc;

use descent::parse_events;
use descent_lower::lower;
use gir_syntax::load_grammar;
use lexgen::compile as lex_compile;
use runtime_core::events::Event;
use runtime_core::tree::{GreenChild, GreenNode};

/// `group` declares `sync="close"`. The FOLLOW fixpoint for `group`
/// also contains `$` (group sits before `end` in `outer`), so the
/// declaration is strictly narrower than the inference.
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

/// The same grammar without the declaration.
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

/// The malformed input: after `x`, `$` appears where `group` wants its
/// `close`. Under the declared (narrow) sync set `$` is placeable
/// garbage — the engine junk-bumps it inside `group`. Under the
/// inferred set `$` is a sync token (it can follow `group` in `outer`)
/// — the engine treats it as the missing closer's site instead, and
/// the junk lands in `outer` after `group` closed.
const MALFORMED: &str = "( x $";

/// The `$` byte in [`MALFORMED`].
const DOLLAR_OFFSET: u32 = 4;

/// The declared set reaches the descriptor and wins over the inference.
#[test]
fn declared_sync_wins_over_follow_inference() {
    let grammar = load_grammar(DECLARED).expect("declared grammar loads");
    let lowered = lower(&grammar).expect("declared grammar lowers");
    let close_kind = lowered.kind_of_token[1]; // `close` is token #1
    let sync = &lowered.desc.rules[group_desc_index(&lowered)].sync;
    assert_eq!(sync, &vec![close_kind], "declared set is exactly [close]");

    let plain = load_grammar(PLAIN).expect("plain grammar loads");
    let plain_lowered = lower(&plain).expect("plain grammar lowers");
    let end_kind = plain_lowered.kind_of_token[3]; // `end` is token #3
    let inferred = &plain_lowered.desc.rules[group_desc_index(&plain_lowered)].sync;
    assert!(
        inferred.contains(&close_kind) && inferred.contains(&end_kind),
        "inferred set covers both contexts: {inferred:?}"
    );
}

/// Tree shape over the same malformed input: under the declared
/// (narrow) set `$` is placeable garbage — junk-bumped inside `group`,
/// and `outer` then misses its `end` at EOF (two error sites). Under
/// the inference `$` is a sync token: `group` closes with a missing
/// marker and `outer` consumes `$` as its own `end` — one error site,
/// no junk region at all.
#[test]
fn declared_set_moves_the_junk_region() {
    let declared = parse_malformed(DECLARED);
    let plain = parse_malformed(PLAIN);
    assert_eq!(
        declared.errors, 2,
        "declared: group junk-bumps `$`, outer misses its end"
    );
    assert!(
        declared.junk_inside_group,
        "declared: the junk ERROR region nests inside group"
    );
    assert_eq!(
        plain.errors, 1,
        "inferred: `$` is group's sync site, then outer's own end token"
    );
    assert!(
        plain.junk_ranges.is_empty(),
        "inferred: no junk region covers `$`"
    );
}

/// The event stream stays structurally sound in both runs (one
/// [`Event::Error`] per error site).
#[test]
fn both_runs_carry_one_error_event_per_site() {
    for text in [&DECLARED, &PLAIN] {
        let grammar = load_grammar(text).expect("grammar loads");
        let lowered = lower(&grammar).expect("grammar lowers");
        let scanner = lex_compile(&grammar).expect("grammar lexes");
        let tokens = lowered.feed(&scanner, MALFORMED);
        let run = parse_events(&lowered.desc, &tokens, MALFORMED);
        let error_events = run
            .events
            .iter()
            .filter(|event| matches!(event, Event::Error { .. }))
            .count();
        assert_eq!(error_events, run.errors, "{text:?}");
    }
}

/// A parsed malformed document: the error count, the junk (`$`) byte
/// ranges, and whether an ERROR region wrapping them is a direct child
/// of `group`.
struct MalformedRun {
    errors: usize,
    junk_ranges: Vec<Range<u32>>,
    junk_inside_group: bool,
}

/// Index into `lowered.desc.rules` of the `group` rule.
fn group_desc_index(lowered: &descent_lower::Lowered) -> usize {
    let group_kind = lowered.kind_of_rule[1].expect("group is a node rule");
    lowered
        .desc
        .rules
        .iter()
        .position(|rule| rule.node_kind == group_kind)
        .expect("group has a descriptor")
}

/// Run `text` (a grammar source) over [`MALFORMED`] through the full
/// pipeline and inspect the tree.
fn parse_malformed(text: &str) -> MalformedRun {
    let grammar = load_grammar(text).expect("grammar loads");
    let lowered = lower(&grammar).expect("grammar lowers");
    let group_kind = lowered.kind_of_rule[1].expect("group is a node rule");
    let scanner = lex_compile(&grammar).expect("grammar lexes");
    let tokens = lowered.feed(&scanner, MALFORMED);
    let run = parse_events(&lowered.desc, &tokens, MALFORMED);

    let trivia_kind = lowered.trivia_kind.expect("fixture declares trivia");
    // The root wraps every assigned kind — one past the bad sentinel.
    let root_kind = lowered.bad_kind + 1;
    let tree: Arc<GreenNode> = descent::green_tree(&run, MALFORMED, root_kind, trivia_kind)
        .expect("malformed input still builds a tree");

    let mut junk_ranges = Vec::new();
    let mut junk_inside_group = false;
    walk_for_junk(
        &tree,
        group_kind,
        0,
        DOLLAR_OFFSET,
        &mut junk_ranges,
        &mut junk_inside_group,
    );
    MalformedRun {
        errors: run.errors,
        junk_ranges,
        junk_inside_group,
    }
}

/// DFS the green tree collecting ERROR spans that cover `target`, and
/// noting whether one is a direct child of a `group_kind` node. Byte
/// ranges are derived along the walk (leaves carry no offsets).
fn walk_for_junk(
    node: &GreenNode,
    group_kind: u16,
    start: u32,
    target: u32,
    junk_ranges: &mut Vec<Range<u32>>,
    junk_inside_group: &mut bool,
) {
    let mut cursor = start;
    for child in &node.children {
        let len = child.text_len();
        if let GreenChild::Node(inner) = child {
            let covers = cursor <= target && target < cursor + len;
            if inner.kind == runtime_core::ERROR_KIND && covers {
                junk_ranges.push(cursor..cursor + len);
                *junk_inside_group |= node.kind == group_kind;
            }
            walk_for_junk(
                inner,
                group_kind,
                cursor,
                target,
                junk_ranges,
                junk_inside_group,
            );
        }
        cursor += len;
    }
}
