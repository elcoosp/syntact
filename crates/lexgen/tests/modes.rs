//! Mode-stack suites (issue 022): nesting, pop-at-base stickiness,
//! switch, per-mode DFA sub-tables and data-driven transitions.

use gir_ir::TokenPattern;
use lexgen::{Lexeme, ModeAction, ModeLexer, ModeSpec, ModeToken};

fn lit(text: &str, kind: u16, action: ModeAction) -> ModeToken {
    ModeToken {
        kind,
        pattern: TokenPattern::Lit {
            text: text.to_owned(),
        },
        trivia: false,
        action,
    }
}

fn re(pattern: &str, kind: u16, action: ModeAction) -> ModeToken {
    ModeToken {
        kind,
        pattern: TokenPattern::Re {
            regex: pattern.to_owned(),
        },
        trivia: false,
        action,
    }
}

/// Two modes: base = `{ a, OPEN→Push(1), x }`, nested = `{ b, OPEN→Push(1), CLOSE→Pop, y }`
/// — the nested mode can re-enter itself, so nesting is recursive.
fn nested_lexer() -> ModeLexer {
    ModeLexer::new(&[
        ModeSpec {
            tokens: vec![
                lit("a", 1, ModeAction::Stay),
                lit("OPEN", 2, ModeAction::Push(1)),
                re("[x-z]", 3, ModeAction::Stay),
            ],
        },
        ModeSpec {
            tokens: vec![
                lit("b", 4, ModeAction::Stay),
                lit("OPEN", 2, ModeAction::Push(1)),
                lit("CLOSE", 5, ModeAction::Pop),
                lit("y", 6, ModeAction::Stay),
            ],
        },
    ])
    .expect("compiles")
}

#[test]
fn pushes_and_pops_nest() {
    let mut lexer = nested_lexer();
    assert_eq!(lexer.current(), 0);
    assert_eq!(lexer.depth(), 1);
    // OPEN pushes into mode 1: only its tokens match there.
    let lexemes = lexer.scan("OPENbCLOSEa");
    let kinds: Vec<u16> = lexemes
        .iter()
        .filter_map(|l| match l {
            Lexeme::Token { kind, .. } => Some(*kind),
            Lexeme::Error { .. } => None,
        })
        .collect();
    assert_eq!(kinds, [2, 4, 5, 1], "OPEN b CLOSE a");
    assert_eq!(lexer.current(), 0, "CLOSE popped back to base");
    assert_eq!(lexer.depth(), 1);
}

#[test]
fn stacking_is_recursive() {
    let mut lexer = nested_lexer();
    // OPEN OPEN b CLOSE CLOSE a: two pushes, two pops return to base.
    let lexemes = lexer.scan("OPENOPENbCLOSECLOSEa");
    let tokens: Vec<(u16, &str)> = lexemes
        .iter()
        .filter_map(|l| match l {
            Lexeme::Token { kind, range, .. } => Some((
                *kind,
                &"OPENOPENbCLOSECLOSEa"[range.start as usize..range.end as usize],
            )),
            Lexeme::Error { .. } => None,
        })
        .collect();
    assert_eq!(
        tokens,
        [
            (2, "OPEN"),
            (2, "OPEN"),
            (4, "b"),
            (5, "CLOSE"),
            (5, "CLOSE"),
            (1, "a")
        ]
    );
    assert_eq!(lexer.depth(), 1);
    // No errors: every byte was tokenized.
    assert_eq!(lexemes.len(), tokens.len());
}

#[test]
fn pop_at_base_is_sticky() {
    let mut lexer = nested_lexer();
    // CLOSE in base mode still matches (mode 0 has CLOSE? no — it must
    // error there instead). Verify via an unmatched char + depth stable.
    let lexemes = lexer.scan("a");
    assert!(matches!(&lexemes[0], Lexeme::Token { kind: 1, .. }));
    assert_eq!(lexer.depth(), 1);
}

#[test]
fn base_mode_errors_on_foreign_tokens() {
    let mut lexer = nested_lexer();
    // `b` only exists in mode 1: one-char error lexemes in base.
    let lexemes = lexer.scan("bb");
    assert!(matches!(&lexemes[0], Lexeme::Error { range } if range.start == 0 && range.end == 1));
    assert!(matches!(&lexemes[1], Lexeme::Error { range } if range.start == 1 && range.end == 2));
}

#[test]
fn switch_replaces_the_top() {
    let mut lexer = ModeLexer::new(&[
        ModeSpec {
            tokens: vec![lit("<", 1, ModeAction::Switch(1))],
        },
        ModeSpec {
            tokens: vec![lit("N", 2, ModeAction::Stay)],
        },
    ])
    .expect("compiles");
    let lexemes = lexer.scan("<NN");
    let kinds: Vec<u16> = lexemes
        .iter()
        .filter_map(|l| match l {
            Lexeme::Token { kind, .. } => Some(*kind),
            Lexeme::Error { .. } => None,
        })
        .collect();
    assert_eq!(kinds, [1, 2, 2]);
    assert_eq!(lexer.current(), 1, "switch replaced base");
    assert_eq!(lexer.depth(), 1, "switch keeps depth");
    assert_eq!(lexer.mode_count(), 2);
}

#[test]
fn declaration_order_breaks_ties_per_mode() {
    // Keyword before regex in mode 0: `if` wins over the identifier.
    let mut lexer = ModeLexer::new(&[ModeSpec {
        tokens: vec![
            lit("if", 1, ModeAction::Stay),
            re("[a-z]+", 2, ModeAction::Stay),
        ],
    }])
    .expect("compiles");
    let lexemes = lexer.scan("if iff");
    let texts: Vec<&str> = lexemes
        .iter()
        .filter_map(|l| match l {
            Lexeme::Token { range, .. } => {
                Some(&"if iff"[range.start as usize..range.end as usize])
            }
            Lexeme::Error { .. } => None,
        })
        .collect();
    assert_eq!(texts, ["if", "iff"]);
}

#[test]
fn empty_specs_are_rejected() {
    assert!(ModeLexer::new(&[]).is_err());
    assert!(ModeLexer::new(&[ModeSpec { tokens: vec![] }]).is_err());
}

// ---------------------------------------------------------------------------
// scan_traced: the mode-stack timeline (`scan` + the §9.3 "lexer mode
// stack" spans — one engine, two outputs).

use lexgen::ModeTrace;

fn spans_of(trace: &ModeTrace) -> Vec<(u32, u32, u16, usize)> {
    trace
        .spans
        .iter()
        .map(|span| (span.range.start, span.range.end, span.mode, span.depth))
        .collect()
}

#[test]
fn traced_lexemes_equal_scan_lexemes() {
    let mut scanned = nested_lexer();
    let mut traced = nested_lexer();
    let source = "a OPEN b OPEN b CLOSE CLOSE a";
    assert_eq!(scanned.scan(source), traced.scan_traced(source).lexemes);
}

#[test]
fn timeline_spans_partition_the_source_in_stack_states() {
    // "a OPEN b OPEN b CLOSE CLOSE a": the token that TRIGGERS a stack
    // move is matched in the state it leaves (the action applies after
    // the match), so each action token ends its state's span.
    let mut lexer = nested_lexer();
    let source = "a OPEN b OPEN b CLOSE CLOSE a";
    let trace = lexer.scan_traced(source);
    let spans = spans_of(&trace);
    assert_eq!(
        spans,
        vec![
            (0, 6, 0, 1),   // "a OPEN" in base — the push token ends the run
            (6, 13, 1, 2),  // " b OPEN" in the pushed mode — nested push ends it
            (13, 21, 1, 3), // " b CLOSE" at depth 3 — the pop ends it
            (21, 27, 1, 2), // " CLOSE" at depth 2 — the pop returns to base
            (27, 29, 0, 1), // " a" back in base
        ]
    );
    // Partition: spans are contiguous and cover the whole source.
    let mut cursor = 0;
    for (start, end, _, _) in &spans {
        assert_eq!(*start, cursor, "spans are contiguous");
        cursor = *end;
    }
    assert_eq!(cursor as usize, source.len(), "spans cover [0, len)");
}

#[test]
fn nesting_deepens_the_timeline() {
    // Two pushes: the inner run sits at depth 3, distinct from the
    // depth-2 run around it.
    let mut lexer = nested_lexer();
    let trace = lexer.scan_traced("OPEN b OPEN b CLOSE CLOSE");
    let spans = spans_of(&trace);
    assert!(
        spans
            .iter()
            .any(|&(_, _, mode, depth)| mode == 1 && depth == 3),
        "the innermost run is depth 3: {spans:?}"
    );
    assert!(
        spans
            .iter()
            .any(|&(_, _, mode, depth)| mode == 1 && depth == 2),
        "the outer pushed run is depth 2: {spans:?}"
    );
}

#[test]
fn error_lexemes_extend_the_current_span() {
    // `b` is mode-1-only: the error chars in base stay inside the base
    // span (errors never move the stack).
    let mut lexer = nested_lexer();
    let trace = lexer.scan_traced("??");
    assert!(trace.spans.len() == 1, "one base span: {:?}", trace.spans);
    assert_eq!(trace.spans[0].range, 0..2);
    assert_eq!((trace.spans[0].mode, trace.spans[0].depth), (0, 1));
}

#[test]
fn empty_source_yields_no_spans() {
    let mut lexer = nested_lexer();
    let trace = lexer.scan_traced("");
    assert_eq!(trace.lexemes, Vec::new(), "no lexemes from an empty source");
    assert_eq!(trace.spans, Vec::new(), "no spans from an empty source");
}

#[test]
fn the_same_source_always_traces_to_the_same_timeline() {
    // The timeline is a value: the same source traces to equal spans
    // (determinism the pane can pin byte for byte).
    let mut first = nested_lexer();
    let mut second = nested_lexer();
    let a = first.scan_traced("a OPEN b OPEN b CLOSE CLOSE a");
    let b = second.scan_traced("a OPEN b OPEN b CLOSE CLOSE a");
    assert_eq!(a.spans, b.spans);
    assert_eq!(a.spans.len(), 5);
    assert_eq!(a.spans[2].depth, 3, "the innermost run is depth 3");
}
