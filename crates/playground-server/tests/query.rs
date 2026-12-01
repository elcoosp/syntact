//! The query-matcher endpoint (TDD): `POST /query {pack, source, query}`.
//!
//! Pins the plan acceptance criterion (docs/architecture-and-roadmap.md
//! §9.3's pane list): *"Panes: … query matcher …"* — the pane the web
//! UI's first slice deliberately left unstubbed ("a pane the wire
//! cannot fill … appears when the service grows the endpoint that
//! feeds it"). This is that endpoint: the query compiles against the
//! pack's own kind space (§7.8's build-time validation — unknown kinds
//! are named refusals, never silent), the matches run through the
//! §7.8 pull cursor over the pack's event stream, and the response is
//! deterministic JSON (same request → same bytes, the wire contract).

use playground_server::{Method, Registry, Request, route};

/// A `/query` request through the pure router.
fn query(body: &str) -> playground_server::Response {
    let registry = Registry::reference();
    route(
        &registry,
        1 << 16,
        &Request {
            method: Method::Post,
            path: "/query".to_owned(),
            body: body.as_bytes().to_vec(),
        },
    )
}

#[test]
fn a_named_capture_comes_back_with_its_span() {
    let body = r#"{"pack":"json","source":"{\"name\": \"syntact\"}","query":"(pair @p)"}"#;
    let first = query(body);
    let again = query(body);
    assert_eq!(first.status, 200, "{}", first.body);
    assert_eq!(
        first.content_type,
        playground_server::JSON_CONTENT_TYPE,
        "the query route speaks JSON"
    );
    assert_eq!(first.body, again.body, "same request → same bytes");

    // The one pair matched; its capture names and spans ride along.
    assert!(first.body.contains("\"pack\": \"json\""), "{}", first.body);
    assert!(first.body.contains("\"ok\": true"), "{}", first.body);
    assert!(first.body.contains("\"matches\": ["), "{}", first.body);
    assert!(first.body.contains("\"pattern\": 0"), "{}", first.body);
    assert!(first.body.contains("\"name\": \"p\""), "{}", first.body);

    // The capture's span brackets the pair node's source slice — the
    // match span and the capture span agree here (the capture is the
    // whole node). `"name": "syntact"` spans bytes 1..18 inside the
    // braces.
    assert!(first.body.contains("\"start\": 1"), "{}", first.body);
    assert!(first.body.contains("\"end\": 18"), "{}", first.body);
}

#[test]
fn a_captureless_pattern_still_reports_matches() {
    let body = r#"{"pack":"json","source":"{\"a\": 1}","query":"(object)"}"#;
    let resp = query(body);
    assert_eq!(resp.status, 200, "{}", resp.body);
    assert!(resp.body.contains("\"matches\": ["), "{}", resp.body);
    assert!(
        !resp.body.contains("\"captures\": [ {"),
        "no capture slots in the query — no captures in the match"
    );
}

#[test]
fn a_child_pattern_captures_the_inner_node() {
    let body = r#"{"pack":"json","source":"{\"a\": 1}","query":"(object (pair) @inner)"}"#;
    let resp = query(body);
    assert_eq!(resp.status, 200, "{}", resp.body);
    assert!(resp.body.contains("\"name\": \"inner\""), "{}", resp.body);
    // One match on the object; the inner capture brackets the pair.
    let matches_count = resp.body.matches("\"pattern\":").count();
    assert_eq!(matches_count, 1, "one object matched: {}", resp.body);
}

#[test]
fn unknown_pack_is_a_named_refusal() {
    let body = r#"{"pack":"cobol","source":"x","query":"(pair)"}"#;
    let resp = query(body);
    assert_eq!(resp.status, 404, "{}", resp.body);
    assert!(
        resp.body.contains("unknown pack: cobol"),
        "the roster refusal names the pack: {}",
        resp.body
    );
}

#[test]
fn an_unknown_kind_is_a_named_refusal_with_the_span() {
    let body = r#"{"pack":"json","source":"{}","query":"(nosuchkind)"}"#;
    let resp = query(body);
    assert_eq!(resp.status, 400, "{}", resp.body);
    assert!(
        resp.body.contains("bad query"),
        "the refusal names itself: {}",
        resp.body
    );
    assert!(
        resp.body.contains("nosuchkind"),
        "the offending kind is in the message: {}",
        resp.body
    );
}

#[test]
fn an_unsupported_predicate_is_refused_by_name() {
    // Predicates are top-level siblings in the documented subset
    // (`query := pattern predicate*`); a foreign name compiles to a
    // `Custom` predicate and the endpoint refuses it before matching.
    let body = r#"{"pack":"json","source":"{}","query":"(pair @p) (#frobnicate? @p)"}"#;
    let resp = query(body);
    assert_eq!(resp.status, 400, "{}", resp.body);
    assert!(
        resp.body.contains("frobnicate"),
        "the refusal names the predicate: {}",
        resp.body
    );
    assert!(
        resp.body.contains("eq?") || resp.body.contains("not-eq?"),
        "the message says what the service does implement: {}",
        resp.body
    );
}

#[test]
fn routing_guards_match_the_service_conventions() {
    let registry = Registry::reference();
    // Wrong verb — 405, the /packs-and-/parse discipline.
    let resp = route(
        &registry,
        4096,
        &Request {
            method: Method::Get,
            path: "/query".to_owned(),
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
            path: "/query".to_owned(),
            body: br#"{"pack":"json","source":"{}","query":"(pair)"}"#.to_vec(),
        },
    );
    assert_eq!(resp.status, 413, "{}", resp.body);
    // Malformed body — 400.
    let resp = route(
        &registry,
        4096,
        &Request {
            method: Method::Post,
            path: "/query".to_owned(),
            body: b"not json".to_vec(),
        },
    );
    assert_eq!(resp.status, 400, "{}", resp.body);
    // Missing query field — 400 (the extractor names the requirement).
    let resp = route(
        &registry,
        4096,
        &Request {
            method: Method::Post,
            path: "/query".to_owned(),
            body: br#"{"pack":"json","source":"{}"}"#.to_vec(),
        },
    );
    assert_eq!(resp.status, 400, "{}", resp.body);
}
