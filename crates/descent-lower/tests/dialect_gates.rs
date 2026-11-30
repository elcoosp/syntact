//! The dialect gates on the lowering (roadmap §5.4 row 6 TDD: the
//! selection seam).
//!
//! Plan line pinned: §5.4's annotations table row *"`@dialect(name)`
//! gates | all passes | single dialect"* — the consumer column names
//! the passes, and the passes share one funnel: the descriptor program
//! `descent_lower` builds is what the interpreter runs and what the
//! codegen emitter consumes. The selection seam
//! ([`descent_lower::lower_selected`]) projects dialect-gated rules out
//! of that one program; `lower()` keeps every dialect active (the
//! default-inference column — no selection, every rule applies). The
//! behavioral half is pinned here too: the same input parses clean
//! under the selection that admits the gated rule and carries error
//! regions under the one that does not.

use std::sync::Arc;

use descent::{green_tree, parse_events};
use descent_lower::{Lowered, lower, lower_selected};
use gir_ir::Grammar;
use gir_syntax::load_grammar;
use packs_json::reference;
use runtime_core::input::Source;
use runtime_core::tree::GreenNode;

/// The dialect fixture: the classic ternary extension. `core` parses
/// the bare primary; `lts` extends the grammar with the parenthesized
/// ternary form (heads `{(}` vs `{id}` keep the choice LL(1)-clean).
const DIALECT_GRAMMAR: &str = r#"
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
/// driver): load → lower → lexgen scan → clean feed → engine → tree.
fn parse_under(lowered: &Lowered, grammar: &Grammar, source: &str) -> (Arc<GreenNode>, usize) {
    let scanner = lexgen::compile(grammar).expect("fixture lexes");
    let tokens = lowered.feed(&scanner, source);
    let run = parse_events(&lowered.desc, &tokens, source);
    let tree = green_tree(
        &run,
        source,
        reference::ROOT_KIND,
        lowered.trivia_kind.expect("fixture has trivia"),
    )
    .expect("tree integration never fails structurally");
    (tree, run.errors)
}

/// The selection projects the gated rule out: its kind slot empties,
/// the descriptor table shrinks, and the cold table (parallel to
/// `desc.rules`) shrinks with it.
#[test]
fn the_selection_projects_the_gated_rule_out() {
    let grammar = load_grammar(DIALECT_GRAMMAR).expect("fixture loads");
    let selected = lower_selected(&grammar, &["core".to_owned()]).expect("core selection lowers");

    // Rule declaration order: `expr`(0), `ternary`(1), `primary`(2).
    assert_eq!(
        selected.kind_of_rule[1], None,
        "the gated rule takes no kind in the selected program"
    );
    assert_eq!(
        selected.kind_of_rule[2].is_some() && selected.kind_of_rule[0].is_some(),
        true,
        "the ungated rules keep their kinds"
    );
    assert_eq!(
        selected.desc.rules.len(),
        2,
        "the descriptor table has only the active node rules"
    );
    assert_eq!(
        selected.cold_of_rule.len(),
        selected.desc.rules.len(),
        "the cold table stays parallel to the descriptors"
    );

    // The unselected grammar keeps everything.
    let full = lower(&grammar).expect("unselected lowers");
    assert_eq!(
        full.desc.rules.len(),
        3,
        "no selection — every rule applies"
    );
    assert!(
        full.kind_of_rule[1].is_some(),
        "the gated rule keeps its kind without a selection"
    );
}

/// The behavioral half: the same input parses clean under the
/// selection that admits the gated rule and carries error regions
/// under the one that does not — one grammar, one funnel, two shapes.
#[test]
fn the_selected_program_parses_what_the_selection_admits() {
    let grammar = load_grammar(DIALECT_GRAMMAR).expect("fixture loads");
    let core = lower_selected(&grammar, &["core".to_owned()]).expect("core selection lowers");
    let lts = lower_selected(&grammar, &["core".to_owned(), "lts".to_owned()]).expect("lts lowers");

    let plain = "alpha";
    let extended = "( alpha ? beta : alpha )";

    // `alpha` parses clean under both selections (the ungated base).
    for (name, lowered) in [("core", &core), ("lts", &lts)] {
        let (_, errors) = parse_under(lowered, &grammar, plain);
        assert_eq!(errors, 0, "{name}: the base input is clean");
    }

    // The ternary form parses clean only under the selection that
    // admits the gated rule.
    let (_, core_errors) = parse_under(&core, &grammar, extended);
    assert!(
        core_errors > 0,
        "core: the gated rule's input has no shape to fit — error regions"
    );
    let (_, lts_errors) = parse_under(&lts, &grammar, extended);
    assert_eq!(lts_errors, 0, "lts: the ternary form parses clean");

    // Losslessness holds on both sides (the byte-faithful invariant):
    // the core-selection tree renders back the extended input's bytes
    // even though it rejects its shape.
    let (tree, _) = parse_under(&core, &grammar, extended);
    let source = Source::from_str_unchecked(extended);
    assert_eq!(
        tree.render(&source),
        extended,
        "lossless on errors — render(parse(x)) == x"
    );
}

/// An unknown active dialect name is refused — a typo cannot silently
/// narrow the program.
#[test]
fn an_unknown_active_dialect_is_refused() {
    let grammar = load_grammar(DIALECT_GRAMMAR).expect("fixture loads");
    let err = lower_selected(&grammar, &["core".to_owned(), "nope".to_owned()])
        .expect_err("unknown dialect refused");
    assert!(
        matches!(err, descent_lower::LowerError::UnknownDialect { .. }),
        "unexpected error: {err:?}"
    );
}

/// A gated rule referenced outside an `alt` branch refuses the
/// selection — a sequence cannot simply lose a mandatory element.
/// (The referencing rule is unreferenced itself: bodies lower whether
/// or not anything calls them, so the gate's projection cannot skip
/// past the reference.)
#[test]
fn a_sequence_reference_to_an_inactive_rule_refuses() {
    let text = DIALECT_GRAMMAR.replace(
        "    primary node=\"true\" kind=seq id",
        "    primary node=\"true\" kind=seq id\n    bad     node=\"true\" kind=seq ternary id",
    );
    let grammar = load_grammar(&text).expect("variant loads");
    let err = lower_selected(&grammar, &["core".to_owned()])
        .expect_err("sequence reference to an inactive rule refuses");
    assert!(
        matches!(err, descent_lower::LowerError::DialectInactive { .. }),
        "unexpected error: {err:?}"
    );
    // The same variant lowers fine with the dialect active.
    let lowered = lower_selected(&grammar, &["core".to_owned(), "lts".to_owned()]);
    assert!(lowered.is_ok(), "lts selection admits the reference");
}

/// An `alt` whose every alternative is gated inactive refuses — the
/// choice has nothing left to choose.
#[test]
fn an_all_inactive_alternative_set_refuses() {
    let text = DIALECT_GRAMMAR.replace(
        "    expr    node=\"true\" kind=alt ternary primary",
        "    expr    node=\"true\" kind=alt ternary",
    );
    let grammar = load_grammar(&text).expect("variant loads");
    let err =
        lower_selected(&grammar, &["core".to_owned()]).expect_err("empty alternative set refuses");
    assert!(
        matches!(err, descent_lower::LowerError::DialectAltEmpty { .. }),
        "unexpected error: {err:?}"
    );
}

/// A start rule gated to an inactive dialect refuses — the selected
/// program has no entry point.
#[test]
fn an_inactive_start_rule_refuses() {
    let text = DIALECT_GRAMMAR.replace(
        "    expr    node=\"true\" kind=alt ternary primary",
        "    expr    node=\"true\" dialect=\"lts\" kind=alt ternary primary",
    );
    let grammar = load_grammar(&text).expect("variant loads");
    let err =
        lower_selected(&grammar, &["core".to_owned()]).expect_err("inactive start rule refuses");
    assert!(
        matches!(err, descent_lower::LowerError::DialectStartInactive { .. }),
        "unexpected error: {err:?}"
    );
}
