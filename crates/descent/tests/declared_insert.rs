//! Declared insertion sets in the engine (roadmap §5.4 row 2 TDD: the
//! consumer half).
//!
//! Plan line pinned: §5.4's annotations row *"`@sync [..]`,
//! `@wrap_error`, `insert=[..]` | recovery synthesis | FOLLOW-based
//! sync + cost table defaults"* — together with §5.3's recovery block
//! `value { sync=[…] insert=[true, false, null] }`: the declared list
//! names the tokens a missing-item site inside the rule may
//! materialize. The sync/insert surface and the lowering carrier are
//! pinned by the gir-syntax and descent-lower suites; here the
//! declared set changes what the engine's missing-marker arm emits on
//! the same malformed input: the first declared candidate (author
//! order = priority) materializes as a *typed* zero-width token — a
//! missing `true`, not the opaque [`runtime_core::MISSING_KIND`]
//! sentinel — while an un-annotated grammar keeps the generic marker
//! byte-for-byte (the §7.5 missing-marker convention, unchanged).

use std::sync::Arc;

use descent::parse_events;
use descent_lower::lower;
use gir_syntax::load_grammar;
use lexgen::compile as lex_compile;
use runtime_core::diagnostic::RepairProvenance;
use runtime_core::events::Event;
use runtime_core::input::Source;
use runtime_core::tree::{GreenChild, GreenNode};

/// `value` declares `insert="kw_true,kw_false"` — the keywords a
/// missing item inside `value` may materialize, in priority order
/// (§5.3's `insert=[true, false, null]` shape). The rule consumes its
/// first keyword before the miss, so the recovery fires *inside* the
/// rule (the LL(1) call-site peek lets a never-entered rule close
/// silently — the caller's business, not the declaration's).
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

/// The same grammar without the declaration (the marker default).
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

/// The malformed input: `value` consumes `true`, then misses its
/// mandatory `false` before the enclosing closer. The offending `)`
/// sits in `value`'s FOLLOW-derived sync set, so the missing-item arm
/// fires inside the rule — the declaration decides only what the
/// marker materializes as.
const MALFORMED: &str = "( true )";

/// Run [`MALFORMED`] through the full pipeline for `text`, returning
/// the run plus the generated kind space the assertions compare in:
/// the generated kind of IR token #2 (`kw_true`) and the generated
/// node kind of IR rule #1 (`value`).
fn run_malformed(text: &str) -> (descent::Run, u16, u16) {
    let grammar = load_grammar(text).expect("grammar loads");
    let lowered = lower(&grammar).expect("grammar lowers");
    let kw_true_gen = lowered.kind_of_token[2];
    let value_kind_gen = lowered.kind_of_rule[1].expect("value is a node rule");
    let scanner = lex_compile(&grammar).expect("grammar lexes");
    let tokens = lowered.feed(&scanner, MALFORMED);
    let run = parse_events(&lowered.desc, &tokens, MALFORMED);
    (run, kw_true_gen, value_kind_gen)
}

/// A declared set materializes the first candidate as a typed
/// zero-width marker: the run's token stream carries `kw_true` at
/// `prev_token_end`, not the MISSING sentinel — and the site's
/// provenance names the declared layer.
#[test]
fn declared_set_materializes_the_first_candidate() {
    let (run, kw_true_gen, _) = run_malformed(DECLARED);
    assert_eq!(run.errors, 1, "a missing item is still one error");
    let marker = run
        .tokens
        .iter()
        .find(|(kind, range)| *kind == kw_true_gen && range.is_empty())
        .expect("a zero-width kw_true marker rides the token stream");
    assert_eq!(marker.1.start, 6, "the marker sits at prev_token_end");
    assert!(
        !run.tokens
            .iter()
            .any(|(kind, _)| *kind == runtime_core::MISSING_KIND),
        "the opaque sentinel is replaced by the typed marker"
    );
    let site = run.error_sites.last().expect("one error site");
    assert_eq!(
        site.provenance,
        RepairProvenance::DeclaredInsert,
        "the provenance names the declared-insert layer"
    );
}

/// The un-annotated grammar keeps the generic marker byte-for-byte:
/// the MISSING sentinel at the same offset, the `SyncResync`
/// provenance — the §7.5 default the missing-marker suite pins.
#[test]
fn plain_grammar_keeps_the_generic_marker() {
    let (run, _, _) = run_malformed(PLAIN);
    assert_eq!(run.errors, 1);
    let marker = run
        .tokens
        .iter()
        .find(|(kind, range)| *kind == runtime_core::MISSING_KIND && range.is_empty())
        .expect("the MISSING sentinel rides the token stream");
    assert_eq!(marker.1.start, 6);
    let site = run.error_sites.last().expect("one error site");
    assert_eq!(site.provenance, RepairProvenance::SyncResync);
}

/// Both runs build a lossless tree over the malformed input (the
/// zero-width marker renders nothing), and the declared tree's
/// `value` node carries the typed zero-width token child where the
/// plain tree carries the sentinel.
#[test]
fn both_runs_stay_lossless_and_type_the_marker_node() {
    for (text, declared) in [(DECLARED, true), (PLAIN, false)] {
        let grammar = load_grammar(text).expect("grammar loads");
        let lowered = lower(&grammar).expect("grammar lowers");
        let kw_true_gen = lowered.kind_of_token[2];
        let value_kind_gen = lowered.kind_of_rule[1].expect("value is a node rule");
        let trivia_kind = lowered.trivia_kind.expect("fixture declares trivia");
        let root_kind = lowered.bad_kind + 1;
        let scanner = lex_compile(&grammar).expect("grammar lexes");
        let tokens = lowered.feed(&scanner, MALFORMED);
        let run = parse_events(&lowered.desc, &tokens, MALFORMED);
        let tree: Arc<GreenNode> = descent::green_tree(&run, MALFORMED, root_kind, trivia_kind)
            .expect("malformed input still builds a tree");
        assert_eq!(
            tree.render(&Source::from_str_unchecked(MALFORMED)),
            MALFORMED,
            "{text:?}"
        );

        // The `value` node carries exactly one zero-width token child —
        // the marker — and its kind distinguishes the halves.
        let expected_kind = if declared {
            kw_true_gen
        } else {
            runtime_core::MISSING_KIND
        };
        let marker_kinds = zero_width_token_kinds_under(&tree, value_kind_gen);
        assert_eq!(
            marker_kinds,
            vec![expected_kind],
            "{text:?}: the value node's marker kind"
        );
    }
}

/// The junk arm is untouched by the declaration: an unprotected
/// offender (here `x`) still junk-bumps inside the rule, declared set
/// or not — and no marker materializes.
#[test]
fn the_junk_arm_ignores_the_declaration() {
    let grammar = load_grammar(DECLARED).expect("grammar loads");
    let lowered = lower(&grammar).expect("grammar lowers");
    let kw_true_gen = lowered.kind_of_token[2];
    let scanner = lex_compile(&grammar).expect("grammar lexes");
    let source = "( true x )";
    let tokens = lowered.feed(&scanner, source);
    let run = parse_events(&lowered.desc, &tokens, source);
    assert_eq!(run.errors, 1, "the junk token is one error");
    assert!(
        run.events.iter().any(|event| matches!(
            event,
            Event::Start {
                kind: runtime_core::ERROR_KIND,
                ..
            }
        )),
        "the offending token wraps in an ERROR node"
    );
    assert!(
        !run.tokens
            .iter()
            .any(|(kind, range)| *kind == kw_true_gen && range.is_empty()),
        "no marker materializes — the junk arm runs"
    );
}

/// DFS the green tree collecting the zero-width token kinds directly
/// under the `owner_kind` node — on these fixtures the marker is the
/// only zero-width token a rule can carry.
fn zero_width_token_kinds_under(root: &GreenNode, owner_kind: u16) -> Vec<u16> {
    let mut found = Vec::new();
    walk(root, owner_kind, &mut found);
    found
}

fn walk(node: &GreenNode, owner_kind: u16, found: &mut Vec<u16>) {
    for child in &node.children {
        match child {
            GreenChild::Token { kind, text_len } => {
                if node.kind == owner_kind && *text_len == 0 {
                    found.push(*kind);
                }
            }
            GreenChild::Node(inner) => walk(inner, owner_kind, found),
        }
    }
}
