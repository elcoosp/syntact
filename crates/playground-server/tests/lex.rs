//! The lex-mode endpoint (TDD): `POST /lex {pack, source}`.
//!
//! Pins the plan acceptance criterion (docs/architecture-and-roadmap.md
//! §9.3's pane list): *"Panes: … parse-state trace overlay, **lexer mode
//! stack**, recovery visualization …"* — the pane the service's own UI
//! doc left unfilled ("the trace overlay and mode stack wait on
//! automaton and lex-mode facets the registry does not carry yet", and
//! the bench-pane changelog entry's "no pack runs the lexgen mode lexer
//! yet"). This is the endpoint that closes the mode-stack half: the
//! pack's lex-mode facet runs the `lexgen::ModeLexer` over the pasted
//! source and the response is the deterministic mode-stack timeline the
//! pane renders.

use playground_server::{Method, Registry, Request, route};

/// A `/lex` request through the pure router.
fn lex(body: &str) -> playground_server::Response {
    let registry = Registry::reference();
    route(
        &registry,
        1 << 16,
        &Request {
            method: Method::Post,
            path: "/lex".to_owned(),
            body: body.as_bytes().to_vec(),
        },
    )
}

#[test]
fn the_mode_stack_timeline_comes_back_for_csv() {
    // `a,b\n"x""y",c\n` — the push token (the opening quote at 4) is
    // matched in the base mode, so the base run is 0..5; the pushed run
    // covers the body plus the closing quote (matched in the pushed
    // mode, the pop applies after): 5..10; the rest is base again.
    let body = r#"{"pack":"csv","source":"a,b\n\"x\"\"y\",c\n"}"#;
    let first = lex(body);
    let again = lex(body);
    assert_eq!(first.status, 200, "{}", first.body);
    assert_eq!(
        first.content_type,
        playground_server::JSON_CONTENT_TYPE,
        "the lex route speaks JSON"
    );
    assert_eq!(first.body, again.body, "same request → same bytes");

    // The mode names ride the response (the pane's stack labels) — the
    // CSV pack's two declared modes in id order.
    assert!(first.body.contains("\"pack\": \"csv\""), "{}", first.body);
    assert!(
        first.body.contains("\"modes\": ["),
        "the mode table rides the response: {}",
        first.body
    );
    assert!(first.body.contains("\"csv\""), "{}", first.body);
    assert!(first.body.contains("\"quoted\""), "{}", first.body);

    // The timeline: base 0..5, the quoted run 5..10 at depth 2, base
    // 10..13 — spans partition the source in scan order.
    assert!(
        first
            .body
            .contains("{\"start\": 0, \"end\": 5, \"mode\": 0, \"depth\": 1}"),
        "the opening base-mode span: {}",
        first.body
    );
    assert!(
        first
            .body
            .contains("{\"start\": 5, \"end\": 10, \"mode\": 1, \"depth\": 2}"),
        "the quoted-field body runs in the pushed mode: {}",
        first.body
    );
    assert!(
        first
            .body
            .contains("{\"start\": 10, \"end\": 13, \"mode\": 0, \"depth\": 1}"),
        "the closing base-mode span: {}",
        first.body
    );
}

#[test]
fn an_unterminated_quote_runs_to_eof_in_the_quoted_mode() {
    // RFC 4180 quoting spans lines, so an unterminated quote has no
    // earlier exit: the mode lexer stays in the pushed mode to EOF —
    // the same boundary the reference parser's error region takes.
    let body = r#"{"pack":"csv","source":"a,\"bcd"}"#;
    let resp = lex(body);
    assert_eq!(resp.status, 200, "{}", resp.body);
    assert!(
        resp.body
            .contains("{\"start\": 3, \"end\": 6, \"mode\": 1, \"depth\": 2}"),
        "the pushed mode runs to EOF: {}",
        resp.body
    );
}

#[test]
fn a_pack_without_the_facet_is_a_named_refusal() {
    // The facet is opt-in per pack; the refusal names the pack instead
    // of rendering an empty stack (the repo's never-silently-skip rule).
    let body = r#"{"pack":"json","source":"{}"}"#;
    let resp = lex(body);
    assert_eq!(resp.status, 400, "{}", resp.body);
    assert!(
        resp.body.contains("no lex-mode facet"),
        "the refusal names itself: {}",
        resp.body
    );
    assert!(
        resp.body.contains("json"),
        "the refusal names the pack: {}",
        resp.body
    );
}

#[test]
fn unknown_pack_is_a_named_refusal() {
    let body = r#"{"pack":"cobol","source":"x"}"#;
    let resp = lex(body);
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
            path: "/lex".to_owned(),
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
            path: "/lex".to_owned(),
            body: br#"{"pack":"csv","source":"a,b"}"#.to_vec(),
        },
    );
    assert_eq!(resp.status, 413, "{}", resp.body);
    // Malformed body — 400.
    let resp = route(
        &registry,
        4096,
        &Request {
            method: Method::Post,
            path: "/lex".to_owned(),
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
            path: "/lex".to_owned(),
            body: br#"{"pack":"csv"}"#.to_vec(),
        },
    );
    assert_eq!(resp.status, 400, "{}", resp.body);
}
