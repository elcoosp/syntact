//! The parse-state reuse contract on the green tree (TDD).
//!
//! Plan lines pinned (docs/architecture-and-roadmap.md):
//! - §7.6 green header: `parse_state: StateId, // u16 — the reuse
//!   contract (§7.4)` — every node carries the state its parse began in;
//! - ADR-005: "`parse_state` … stored per node from day 1";
//! - §7.7 step 4: the reuse predicates compare the recorded state — the
//!   stamps below are what the incremental engine's state gate reads.
//!
//! Identity contract: `parse_state` is reuse metadata, NOT content —
//! equal-content subtrees stay equal (and intern to one `Arc`) whatever
//! their states, and an intern hit keeps the canonical instance's state
//! (a state mismatch can only ever *reject* reuse — conservative, never
//! unsound). Empty nodes (no tokens) stay unstamped: there is no state
//! a tokenless region began in.

use std::ops::Range;
use std::sync::Arc;

use runtime_core::events::{Output, Step};
use runtime_core::input::Source;
use runtime_core::sink::Sink as _;
use runtime_core::sink::{drive_sink, drive_sink_with_states, start_states};
use runtime_core::tree::{GreenChild, GreenNode, NodeCache, PARSE_STATE_NONE, TreeBuilder};

/// Pack a step slice into an `Output`.
fn pack(steps: &[Step]) -> Output {
    let mut stream = Vec::new();
    for step in steps {
        match *step {
            Step::Enter { kind } => stream.push(Output::pack_enter(kind)),
            Step::Exit => stream.push(Output::pack_exit()),
            Step::Token { kind, n_raw } => stream.push(Output::pack_token(kind, n_raw)),
            Step::Error { diag } => stream.push(Output::pack_error(diag)),
        }
    }
    Output { stream }
}

/// One token covering the whole source.
fn full_range(source: &Source<'_>) -> Range<u32> {
    0..u32::try_from(source.len()).expect("source fits u32")
}

#[test]
fn builder_stamps_the_open_node_via_enter_state() {
    let source = Source::from_str_unchecked("ab");
    let cache = Arc::new(NodeCache::new());
    let mut builder = TreeBuilder::with_source(cache, &source);
    builder.enter(0);
    builder.enter_state(7);
    builder.token(1, 0..2, 1);
    builder.exit();
    let root = builder.finish().expect("one root");
    assert_eq!(
        root.parse_state, 7,
        "the stamp lands on the node the state opened"
    );
}

#[test]
fn unstamped_nodes_carry_parse_state_none() {
    let source = Source::from_str_unchecked("ab");
    let cache = Arc::new(NodeCache::new());
    let mut builder = TreeBuilder::with_source(cache, &source);
    builder.enter(0);
    builder.token(1, 0..2, 1);
    builder.exit();
    let root = builder.finish().expect("one root");
    assert_eq!(
        root.parse_state, PARSE_STATE_NONE,
        "no stamp supplied — the node stays unstamped"
    );
}

#[test]
fn empty_nodes_stay_unstamped() {
    // An Enter immediately followed by Exit: no token, no state.
    let source = Source::from_str_unchecked("");
    let cache = Arc::new(NodeCache::new());
    let mut builder = TreeBuilder::with_source(cache, &source);
    builder.enter(0);
    builder.exit();
    let root = builder.finish().expect("one root");
    assert_eq!(
        root.parse_state, PARSE_STATE_NONE,
        "a tokenless region began in no state — the stamp stays NONE"
    );
}

#[test]
fn equality_ignores_parse_state() {
    let make = |state| GreenNode {
        error_cost: 0,
        has_changes: false,
        kind: 3,
        text_len: 2,
        has_error: false,
        parse_state: state,
        children: vec![GreenChild::Token {
            kind: 1,
            text_len: 2,
        }],
    };
    assert_eq!(
        make(4),
        make(9),
        "parse_state is reuse metadata, not content — identity is content"
    );
}

#[test]
fn start_states_derives_per_enter_stamps_from_token_states() {
    // Enter A, Enter B, Token, Exit, Exit — both nodes open on token 0.
    let output = pack(&[
        Step::Enter { kind: 0 },
        Step::Enter { kind: 1 },
        Step::Token { kind: 2, n_raw: 1 },
        Step::Exit,
        Step::Exit,
    ]);
    let stamps = start_states(&output, &[42]);
    assert_eq!(
        stamps,
        vec![42, 42],
        "nested starts at one token share its state"
    );

    // Enter A, Token, Enter B, Token, Exit, Exit — B opens on token 1.
    let output = pack(&[
        Step::Enter { kind: 0 },
        Step::Token { kind: 2, n_raw: 1 },
        Step::Enter { kind: 1 },
        Step::Token { kind: 2, n_raw: 1 },
        Step::Exit,
        Step::Exit,
    ]);
    let stamps = start_states(&output, &[1, 2]);
    assert_eq!(
        stamps,
        vec![1, 2],
        "each node takes its first token's state"
    );
}

#[test]
fn start_states_marks_empty_nodes_unstamped() {
    // Enter A, Enter B, Exit (B empty), Token, Exit — B is tokenless and
    // stays unstamped; A holds the token and takes its state.
    let output = pack(&[
        Step::Enter { kind: 0 },
        Step::Enter { kind: 1 },
        Step::Exit,
        Step::Token { kind: 2, n_raw: 1 },
        Step::Exit,
    ]);
    let stamps = start_states(&output, &[7]);
    assert_eq!(
        stamps,
        vec![7, PARSE_STATE_NONE],
        "the tokenless inner node stays unstamped"
    );
}

#[test]
fn drive_sink_with_states_stamps_the_tree() {
    let source = Source::from_str_unchecked("ab");
    let output = pack(&[
        Step::Enter { kind: 0 },
        Step::Enter { kind: 1 },
        Step::Token { kind: 2, n_raw: 1 },
        Step::Exit,
        Step::Exit,
    ]);
    let ranges = [full_range(&source)];
    let cache = Arc::new(NodeCache::new());
    let mut builder = TreeBuilder::with_source(cache, &source);
    drive_sink_with_states(&output, &ranges, &[5, 9], &mut builder).expect("drives");
    let root = builder.finish().expect("one root");
    assert_eq!(
        root.parse_state, 5,
        "the root takes the stream's first state"
    );
    let inner = root
        .children
        .iter()
        .find_map(|child| match child {
            GreenChild::Node(node) => Some(node.clone()),
            GreenChild::Token { .. } => None,
        })
        .expect("one inner node");
    assert_eq!(inner.parse_state, 9, "the inner node takes its own state");
    // The plain drive is unchanged (no stamps — the default path).
    let cache = Arc::new(NodeCache::new());
    let mut plain = TreeBuilder::with_source(cache, &source);
    drive_sink(&output, &ranges, &mut plain).expect("drives");
    let root = plain.finish().expect("one root");
    assert_eq!(root.parse_state, PARSE_STATE_NONE);
}

#[test]
fn interning_shares_by_content_even_when_states_differ() {
    // Three identical-content nodes stamped with three states: the cache
    // keys on content (two-phase: seen, promote, hit), so the third hits
    // — and the hit keeps the canonical instance's state.
    let stamped = |cache: &Arc<NodeCache>, state: u32| {
        let source = Source::from_str_unchecked("ab");
        let mut builder = TreeBuilder::with_source(Arc::clone(cache), &source);
        builder.enter(0);
        builder.enter_state(state);
        builder.token(1, 0..2, 1);
        builder.exit();
        builder.finish().expect("one root")
    };

    let cache = Arc::new(NodeCache::new());
    let first = stamped(&cache, 11);
    let second = stamped(&cache, 22);
    let third = stamped(&cache, 33);
    assert_eq!(first, second, "content identity ignores the state");
    assert_eq!(second, third);
    let stats = cache.stats();
    assert!(
        stats.node_dedup_hits >= 1,
        "equal-content builds converge on one canonical Arc: {stats:?}"
    );
    assert_eq!(
        third.parse_state, second.parse_state,
        "a hit shares the canonical instance — its state, too (conservative: \
         a stale state can only reject reuse, never mis-accept it)"
    );
}
