//! Expected-set diagnostics at engine error sites (roadmap §7.5 TDD).
//!
//! Plan line pinned: §7.5 *"Diagnostics: every error event carries the
//! expected set from the shadow state (rendered "expected one of `;`,
//! `}`, end of input" — biome's `expected_token_any` format), a
//! severity, and repair provenance."* The engine's analogue of the
//! shadow state's expected set is the mismatch-point expectation: each
//! `Event::Error` the run emits gains one [`runtime_core::diagnostic::
//! ErrorSite`] in [`descent::Run::error_sites`] — severity, which
//! recovery layer fired, the expected kinds, and whether end of input
//! is acceptable at the error point.

use std::ops::Range;

use descent::{Desc, Pat, RuleDesc, Run, parse_events, parse_events_with};
use runtime_core::diagnostic::{RepairProvenance, Severity, TokenSet};

// Kinds (dense, pack-style numbering).
const STRING: u16 = 3;
const NUMBER: u16 = 4;
const COLON: u16 = 12;
const COMMA: u16 = 13;

/// The descriptor grammar under test:
/// `pair = STRING COLON`, document = `(pair)*` with a `Recover` last
/// resort — one rule whose mid-body mismatch is the interesting site.
fn pair_desc() -> Desc {
    Desc {
        rules: vec![RuleDesc {
            node_kind: 2,
            body: Pat::Seq(vec![Pat::Tok(STRING), Pat::Tok(COLON)]),
            sync: vec![COMMA],
            insert: Vec::new(),
            fragile: false,
            margin: None,
            mode_hook: None,
            reuse: false,
        }],
        exprs: vec![],
        start: Pat::Rep(Box::new(Pat::Alt(vec![Pat::Rule(0), Pat::Recover]))),
    }
}

/// Lex `source` into a `(kind, range)` feed: `"a"` → `STRING`, digits →
/// `NUMBER`, punctuation → its byte as the kind.
fn lex(source: &str) -> Vec<(u16, Range<u32>)> {
    let bytes = source.as_bytes();
    let mut feed = Vec::new();
    let mut pos = 0_usize;
    while pos < bytes.len() {
        let start = pos;
        let kind = match bytes[pos] {
            b'"' => {
                pos += 1;
                while pos < bytes.len() && bytes[pos] != b'"' {
                    pos += 1;
                }
                pos = (pos + 1).min(bytes.len());
                STRING
            }
            c if c.is_ascii_digit() => {
                while pos < bytes.len() && bytes[pos].is_ascii_digit() {
                    pos += 1;
                }
                NUMBER
            }
            c => {
                pos += 1;
                u16::from(c)
            }
        };
        feed.push((kind, (start as u32)..(pos as u32)));
    }
    feed
}

/// One error site per emitted `Event::Error`, in order — the carrier the
/// §7.5 paragraph names.
#[test]
fn every_error_event_gains_an_expected_site() {
    // `"a" 1` — the pair rule matches STRING, then fails on COLON:
    // the mismatch point expects `:`, the offending NUMBER is consumed
    // by the sync fallback.
    let run: Run = parse_events(&pair_desc(), &lex("\"a\" 1"), "\"a\" 1");
    assert_eq!(run.errors, 1);
    let error_events = run
        .events
        .iter()
        .filter(|event| matches!(event, runtime_core::events::Event::Error { .. }))
        .count();
    assert_eq!(
        run.error_sites.len(),
        error_events,
        "one error site per Event::Error, in order"
    );
    let site = &run.error_sites[0];
    assert_eq!(site.severity, Severity::Error);
    assert_eq!(site.provenance, RepairProvenance::SyncResync);
    assert!(
        site.expected.contains(COLON),
        "expected `:` at the mismatch"
    );
    assert!(!site.at_eof, "the offending NUMBER was present");
}

#[test]
fn eof_error_site_reports_end_of_input() {
    // `"a"` — COLON expected, feed exhausted: at_eof is the §7.5
    // "end of input" member.
    let run = parse_events(&pair_desc(), &lex("\"a\""), "\"a\"");
    assert_eq!(run.errors, 1);
    let site = &run.error_sites[0];
    assert!(site.expected.contains(COLON));
    assert!(site.at_eof, "the parse ended before `:`");
}

#[test]
fn exhausted_alternatives_union_their_expectations() {
    // A value-alt grammar: both alternatives fail on `}` garbage — the
    // Alt level unions the alternatives' expectations.
    let desc = Desc {
        rules: vec![],
        exprs: vec![],
        start: Pat::Rep(Box::new(Pat::Alt(vec![
            Pat::Alt(vec![Pat::Tok(STRING), Pat::Tok(NUMBER)]),
            Pat::Recover,
        ]))),
    };
    let run = parse_events(&desc, &lex("}"), "}");
    assert_eq!(run.errors, 1);
    let site = &run.error_sites[0];
    assert!(
        site.expected.contains(STRING) && site.expected.contains(NUMBER),
        "the value alternatives union into the string/number pair"
    );
}

#[test]
fn fused_superinstruction_run_keeps_the_same_error_sites() {
    // The §10.2 fused run must equal the generic run byte for byte —
    // error_sites included. A mid-run mismatch inside the fused token
    // shift records the same expectation the generic dispatch does.
    let mut desc = pair_desc();
    desc.rules[0].body = Pat::Seq(vec![
        Pat::Tok(STRING),
        Pat::Tok(COLON),
        Pat::Tok(STRING),
        Pat::Tok(COLON),
    ]);
    let mined = descent::mine(&[&lex("\"a\" 1")], 1, 16);
    let source = "\"a\" 1";
    let generic = parse_events(&desc, &lex(source), source);
    let fused = parse_events_with(&desc, &lex(source), source, Some(&mined));
    assert_eq!(generic, fused, "the fused run is the generic run");
}

#[test]
fn first_set_answers_rule_and_pratt_queries() {
    let desc = pair_desc();
    let mut set = TokenSet::EMPTY;
    for kind in desc.first_set(&Pat::Rule(0)).kinds() {
        set.insert(kind);
    }
    assert!(set.contains(STRING), "pair starts with STRING");
}
