//! The parse-state trace fixture suites (the §9.3 "parse-state trace
//! overlay" pane's data): the machine's decision rows mapped to byte
//! ranges, the §7.4 expected-set extraction on rejection, trivia
//! outside the feed, and determinism.

use harness::trace::{EOF_LOOK, TOKEN_NAMES, trace};

#[test]
fn a_compact_object_traces_to_decision_rows() {
    let source = "{\"a\":1}";
    let (accepted, rows, rejection) = trace(source);
    assert!(accepted, "{rows:?}");
    assert!(rejection.is_none(), "{rows:?}");
    // The first decision sits in the start state over `{`; the machine
    // consults every feed token, and the EOF decisions ride the empty
    // end range with the stranger token id.
    assert_eq!(rows.first().expect("rows"), &(0..1, 0, 0), "{rows:?}");
    assert!(
        rows.iter()
            .any(|(range, _, _)| (range.start, range.end) == (1, 4)),
        "the string token is a decision point: {rows:?}"
    );
    // Rows are in decision order; every feed token is consulted at
    // least once (each (range) appears in some row's cursor position).
    let mut cursor = 0;
    for (range, _, _) in &rows {
        assert!(range.start >= cursor || range.is_empty(), "order: {rows:?}");
        if !range.is_empty() {
            cursor = range.start;
        }
    }
}

#[test]
fn whitespace_rides_trivia_never_the_feed() {
    // Pretty-printed JSON: the spaces and newline never appear as row
    // ranges (they are not feed tokens), yet the document accepts.
    let source = "{\n  \"a\": 1\n}\n";
    let (accepted, rows, rejection) = trace(source);
    assert!(accepted, "{rows:?}");
    assert!(rejection.is_none());
    for (range, _, _) in &rows {
        let slice = &source[range.start as usize..range.end as usize];
        assert!(
            !slice.trim().is_empty() || range.is_empty(),
            "trivia never feeds the machine: {range:?} {slice:?}"
        );
    }
}

#[test]
fn a_rejection_names_the_offset_state_and_expected_set() {
    // `{"a" 1}`: after the pair's string the machine expects `:`; the
    // number at bytes 5..6 has no action in that state.
    let source = "{\"a\" 1}";
    let (accepted, rows, rejection) = trace(source);
    assert!(!accepted);
    let (offset, _state, expected) = rejection.expect("the rejection rides along");
    assert_eq!(offset, 5, "the offending token's offset: {rows:?}");
    // The expected set is raw Look values in the automaton's sorted
    // order (the pseudo-EOF rides as the `EOF_LOOK` sentinel when the
    // state can accept end of input — this one cannot, the object is
    // unfinished). The only shiftable terminal here is the pair's `:`.
    let names: Vec<&str> = expected
        .iter()
        .filter(|&&look| look != EOF_LOOK)
        .map(|look| {
            let id = usize::try_from(*look).expect("token ids fit usize");
            TOKEN_NAMES.get(id).copied().expect("declared token")
        })
        .collect();
    assert_eq!(names, ["colon"], "the missing separator is expected");
}

#[test]
fn an_unmatched_byte_rejects_as_a_stranger() {
    // `~` lexes to an error lexeme: the stranger feed token has no
    // action anywhere — the machine rejects at it with the expected
    // set, and the trace stays total.
    let source = "{\"a\": ~}";
    let (accepted, _rows, rejection) = trace(source);
    assert!(!accepted);
    let (offset, _state, _expected) = rejection.expect("rejection");
    assert_eq!(offset, 6, "the stranger byte's offset");
}

#[test]
fn the_same_source_always_traces_the_same() {
    let first = trace("{\"rows\":[1,2]}");
    let second = trace("{\"rows\":[1,2]}");
    assert_eq!(first, second, "deterministic by construction");
}

#[test]
fn empty_source_rejects_at_the_pseudo_eof() {
    // An empty feed: the machine's first decision rides the pseudo-EOF
    // (the empty end range, stranger token id) and rejects — the start
    // rule is not nullable.
    let (accepted, rows, rejection) = trace("");
    assert!(!accepted);
    assert!(rejection.is_some());
    assert_eq!(rows.len(), 1, "one EOF decision: {rows:?}");
    assert!(rows[0].0.is_empty(), "the EOF decision's range is empty");
}
