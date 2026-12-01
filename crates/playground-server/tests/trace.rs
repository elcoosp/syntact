//! The parse-state trace endpoint (TDD): `POST /trace {pack, source}`.
//!
//! Pins the plan acceptance criterion (docs/architecture-and-roadmap.md
//! §9.3's pane list): *"Panes: … **parse-state trace overlay**, lexer
//! mode stack …"* — the last pane the service's UI doc left unfilled
//! ("it appears when the service grows the per-pack automaton facet its
//! wire needs"). This is that facet's endpoint: the pack's registered
//! shadow automaton drives the §7.4 table machine over the source's
//! token feed and the response is the deterministic positional state
//! trace the pane renders — every `(byte range, state, token)` decision
//! plus the machine's verdict with the §7.4 expected-set extraction on
//! rejection.

use playground_server::{Method, Registry, Request, route};

/// A `/trace` request through the pure router.
fn trace(body: &str) -> playground_server::Response {
    let registry = Registry::reference();
    route(
        &registry,
        1 << 16,
        &Request {
            method: Method::Post,
            path: "/trace".to_owned(),
            body: body.as_bytes().to_vec(),
        },
    )
}

#[test]
fn the_state_trace_comes_back_for_json() {
    let body = r#"{"pack":"json","source":"{\"a\":1}"}"#;
    let first = trace(body);
    let again = trace(body);
    assert_eq!(first.status, 200, "{}", first.body);
    assert_eq!(
        first.content_type,
        playground_server::JSON_CONTENT_TYPE,
        "the trace route speaks JSON"
    );
    assert_eq!(first.body, again.body, "same request → same bytes");

    // The verdict and the per-token decisions: every token's byte range
    // carries the shadow state the machine sat in when it consumed the
    // token, and the names resolve through the facet's token table.
    assert!(first.body.contains("\"pack\": \"json\""), "{}", first.body);
    assert!(
        first.body.contains("\"accepted\": true"),
        "the compact object accepts: {}",
        first.body
    );
    assert!(first.body.contains("\"steps\": ["), "{}", first.body);
    // The first decision sits in the start state over the `{` (bytes
    // 0..1); a later decision consumes the string `a` in the state that
    // shifted it.
    assert!(
        first
            .body
            .contains("{\"start\": 0, \"end\": 1, \"state\": 0, \"token\": 0}"),
        "the opening brace shifts from the start state: {}",
        first.body
    );
    assert!(
        first.body.contains("\"token_names\": ["),
        "the facet's token-name table rides the response: {}",
        first.body
    );
    assert!(first.body.contains("\"lbrace\""), "{}", first.body);
}

#[test]
fn a_rejection_carries_the_offset_and_the_expected_set() {
    // `{"a" 1}`: after the pair's string the machine expects `:`, not
    // the number — the trace reports where it stopped, the state it sat
    // in, and the expected terminal set (the §7.4 extraction the pane
    // overlays).
    let body = r#"{"pack":"json","source":"{\"a\" 1}"}"#;
    let resp = trace(body);
    assert_eq!(resp.status, 200, "{}", resp.body);
    assert!(
        resp.body.contains("\"accepted\": false"),
        "the malformed object rejects: {}",
        resp.body
    );
    assert!(
        resp.body.contains("\"rejection\":"),
        "the rejection rides the response: {}",
        resp.body
    );
    assert!(
        resp.body.contains("\"offset\": 5"),
        "the machine stops at the offending token's offset: {}",
        resp.body
    );
    assert!(
        resp.body.contains("\"colon\""),
        "the expected set names the missing separator: {}",
        resp.body
    );
}

#[test]
fn a_pack_without_the_facet_is_a_named_refusal() {
    // Only the JSON pack carries the fixture automaton today; the other
    // nine refuse by name instead of tracing an automaton they do not
    // have.
    let body = r#"{"pack":"csv","source":"a,b"}"#;
    let resp = trace(body);
    assert_eq!(resp.status, 400, "{}", resp.body);
    assert!(
        resp.body.contains("no parse-state trace facet"),
        "the refusal names itself: {}",
        resp.body
    );
    assert!(
        resp.body.contains("csv"),
        "the refusal names the pack: {}",
        resp.body
    );
}

#[test]
fn unknown_pack_is_a_named_refusal() {
    let body = r#"{"pack":"cobol","source":"x"}"#;
    let resp = trace(body);
    assert_eq!(resp.status, 404, "{}", resp.body);
    assert!(
        resp.body.contains("unknown pack: cobol"),
        "the roster refusal names the pack: {}",
        resp.body
    );
}

#[test]
fn routing_guards_match_the_service_conventions() {
    let registry = Registry::reference();
    // Wrong verb — 405, the /parse-and-/query discipline.
    let resp = route(
        &registry,
        4096,
        &Request {
            method: Method::Get,
            path: "/trace".to_owned(),
            body: Vec::new(),
        },
    );
    assert_eq!(resp.status, 405, "{}", resp.body);
    // Oversize body — 413.
    let resp = route(
        &registry,
        16,
        &Request {
            method: Method::Post,
            path: "/trace".to_owned(),
            body: br#"{"pack":"json","source":"{}"}"#.to_vec(),
        },
    );
    assert_eq!(resp.status, 413, "{}", resp.body);
    // Malformed body — 400.
    let resp = route(
        &registry,
        4096,
        &Request {
            method: Method::Post,
            path: "/trace".to_owned(),
            body: b"not json".to_vec(),
        },
    );
    assert_eq!(resp.status, 400, "{}", resp.body);
    // Missing source field — 400.
    let resp = route(
        &registry,
        4096,
        &Request {
            method: Method::Post,
            path: "/trace".to_owned(),
            body: br#"{"pack":"json"}"#.to_vec(),
        },
    );
    assert_eq!(resp.status, 400, "{}", resp.body);
}
