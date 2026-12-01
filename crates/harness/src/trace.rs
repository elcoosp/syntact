//! The parse-state trace fixture (the §9.3 "parse-state trace overlay"
//! pane's data source): the harness's JSON-shaped shadow automaton, the
//! only per-pack automaton the tree carries (`metrics::json_fixture` is
//! the recovery-calibration fixture), driven positionally. The trace
//! grammar is the calibration fixture's shape plus a whitespace trivia
//! token — so pretty-printed documents trace too — and both the lexer
//! (`lexgen::compile`, the compiler's own scanner: no second lexer
//! engine) and the LR(1) automaton compile from it once, behind
//! `OnceLock`s; each trace call clones nothing but the row list.
//!
//! The walk is the §7.4 table machine (`driver::parse_timeline`): every
//! decision the machine makes lands as a `(state, feed cursor)` row,
//! mapped back to the byte range of the lookahead it consulted — the
//! positional overlay the pane renders, with the §7.4 expected-set
//! extraction on rejection. Deterministic by construction (the machine
//! and the lexer are total and pure): the same source always traces to
//! the same rows.

use std::ops::Range;
use std::sync::OnceLock;

use gir_ir::{Grammar, GrammarBuilder, TokenId};
use lexgen::{Lexeme, Scanner};
use lr_shadow::Automaton;
use lr_shadow::driver::{StateTimeline, parse_timeline};
use lr_shadow::lower::Look;

/// The trace fixture's token names in id order (the wire's name
/// resolution for trace rows and expected sets; the whitespace token —
/// index 11 — never reaches a row: trivia is not a feed token).
pub const TOKEN_NAMES: &[&str] = &[
    "lbrace", "rbrace", "lbrack", "rbrack", "colon", "comma", "string", "number", "true", "false",
    "null",
];

/// The scanner-unmatched stranger (the oracle's convention: a feed
/// terminal no production mentions — the machine rejects it cleanly).
const STRANGER: Look = Look(65535);

/// The pseudo-EOF's raw `Look` value (the expected sets name it last).
pub const EOF_LOOK: u32 = u32::MAX;

/// The trace fixture grammar: the calibration fixture's JSON shape plus
/// a whitespace trivia token (registered last, id 11). Token
/// declaration order IS the id order — [`TOKEN_NAMES`] pins the first
/// eleven.
///
/// # Panics
/// Never for the shipped fixture: the `expect`s fire only if the
/// static builder registrations are rejected (a programming error in
/// this file, not input-dependent).
pub fn trace_fixture() -> &'static Grammar {
    static FIXTURE: OnceLock<Grammar> = OnceLock::new();
    FIXTURE.get_or_init(|| {
        let mut b = GrammarBuilder::new("json-trace");
        let lbrace = b.token_lit("lbrace", "{").expect("t");
        let rbrace = b.token_lit("rbrace", "}").expect("t");
        let left_bracket = b.token_lit("lbrack", "[").expect("t");
        let right_bracket = b.token_lit("rbrack", "]").expect("t");
        let colon = b.token_lit("colon", ":").expect("t");
        let comma = b.token_lit("comma", ",").expect("t");
        let string = b.token_re("string", "\"[^\"]*\"").expect("t");
        let number = b.token_re("number", "[0-9]+").expect("t");
        let kw_true = b.token_lit("true", "true").expect("t");
        let kw_false = b.token_lit("false", "false").expect("t");
        let kw_null = b.token_lit("null", "null").expect("t");
        // Trivia: registered last (id 11), so it lexes as whitespace
        // and never reaches the machine's feed (ADR-008).
        let ws = b.token_re("ws", "[ \\t\\r\\n]+").expect("t");
        b.set_trivia(ws, true);

        let value = b.declare_rule("value").expect("r");
        let object = b.declare_rule("object").expect("r");
        let array = b.declare_rule("array").expect("r");
        let pair = b.declare_rule("pair").expect("r");
        b.set_body(
            value,
            GrammarBuilder::alt(vec![
                GrammarBuilder::rule_ref(object),
                GrammarBuilder::rule_ref(array),
                GrammarBuilder::token_ref(string),
                GrammarBuilder::token_ref(number),
                GrammarBuilder::token_ref(kw_true),
                GrammarBuilder::token_ref(kw_false),
                GrammarBuilder::token_ref(kw_null),
            ]),
        );
        b.set_body(
            object,
            GrammarBuilder::seq(vec![
                GrammarBuilder::token_ref(lbrace),
                GrammarBuilder::opt(GrammarBuilder::rule_ref(pair)),
                GrammarBuilder::rep0(GrammarBuilder::seq(vec![
                    GrammarBuilder::token_ref(comma),
                    GrammarBuilder::rule_ref(pair),
                ])),
                GrammarBuilder::token_ref(rbrace),
            ]),
        );
        b.set_body(
            array,
            GrammarBuilder::seq(vec![
                GrammarBuilder::token_ref(left_bracket),
                GrammarBuilder::opt(GrammarBuilder::rule_ref(value)),
                GrammarBuilder::rep0(GrammarBuilder::seq(vec![
                    GrammarBuilder::token_ref(comma),
                    GrammarBuilder::rule_ref(value),
                ])),
                GrammarBuilder::token_ref(right_bracket),
            ]),
        );
        b.set_body(
            pair,
            GrammarBuilder::seq(vec![
                GrammarBuilder::token_ref(string),
                GrammarBuilder::token_ref(colon),
                GrammarBuilder::rule_ref(value),
            ]),
        );
        b.finish().expect("valid")
    })
}

/// The fixture's compiled scanner (the compiler's own lexer over the
/// fixture's token table — lexeme kinds ARE the token declaration
/// indices, so a lexeme kind maps straight to a [`TokenId`]).
fn scanner() -> &'static Scanner {
    static SCANNER: OnceLock<Scanner> = OnceLock::new();
    // # Panics
    // Never for the shipped fixture: every token pattern compiles (see
    // [`trace_fixture`]).
    SCANNER.get_or_init(|| lexgen::compile(trace_fixture()).expect("the trace fixture compiles"))
}

/// The fixture's shadow automaton (built once; `&Automaton` is shared —
/// the machine only reads its tables).
fn automaton() -> &'static Automaton {
    static AUTOMATON: OnceLock<Automaton> = OnceLock::new();
    AUTOMATON.get_or_init(|| Automaton::build(trace_fixture()))
}

/// One trace row in the registry facet's structural shape (the
/// `kind_names` posture — plain tuples, the harness never depends on
/// the registry): `(byte range, shadow state id, token id)`. The token
/// is the lookahead the machine consulted at that decision; the
/// pseudo-EOF decisions carry the empty range at source end and the
/// stranger id [`u16::MAX`].
pub type TraceRow = (Range<u32>, u32, u16);

/// A machine rejection in the facet's structural shape: `(byte offset,
/// state, expected Looks)` — the offset of the offending feed token
/// (source end when the pseudo-EOF carried no action), the state the
/// machine sat in, and the §7.4 expected set as raw `Look` values
/// ([`EOF_LOOK`] is the pseudo-EOF), in the automaton's sorted order.
pub type TraceRejection = (u32, u32, Vec<u32>);

/// Trace `source` through the fixture automaton: `(accepted, rows,
/// rejection)` — the §9.3 parse-state trace overlay's data. Total and
/// deterministic: unmatched bytes become stranger feed tokens (the
/// machine rejects at them with the expected set), whitespace rides
/// trivia, and the rows are the machine's decision sequence mapped to
/// byte ranges.
#[must_use]
pub fn trace(source: &str) -> (bool, Vec<TraceRow>, Option<TraceRejection>) {
    let lexemes = scanner().scan(source);
    // The machine's feed: non-trivia tokens (kinds ARE token ids) and
    // stranger entries for unmatched bytes, with parallel byte spans so
    // the (state, cursor) rows map back to the source.
    let mut feed: Vec<Look> = Vec::new();
    let mut spans: Vec<Range<u32>> = Vec::new();
    for lexeme in &lexemes {
        match lexeme {
            Lexeme::Token {
                kind,
                range,
                trivia,
            } => {
                if !trivia {
                    feed.push(Look::token(TokenId(*kind)));
                    spans.push(range.clone());
                }
            }
            Lexeme::Error { range } => {
                feed.push(STRANGER);
                spans.push(range.clone());
            }
        }
    }
    let end32 = u32::try_from(source.len()).unwrap_or(u32::MAX);
    let mut timeline = StateTimeline::new();
    let outcome = parse_timeline(automaton(), &feed, &mut timeline);
    let rows: Vec<TraceRow> = timeline
        .steps()
        .iter()
        .map(|&(state, cursor)| {
            let range = spans.get(cursor).cloned().unwrap_or(end32..end32);
            let token = feed
                .get(cursor)
                .map_or(u16::MAX, |look| u16::try_from(look.0).unwrap_or(u16::MAX));
            (range, state, token)
        })
        .collect();
    let rejection = outcome.error.map(|error| {
        let offset = spans.get(error.at).map_or(end32, |range| range.start);
        let expected = error.expected.iter().map(|look| look.0).collect();
        (offset, error.state, expected)
    });
    (outcome.accepted, rows, rejection)
}
