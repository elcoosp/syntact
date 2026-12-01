//! The permalink endpoints (TDD): `POST /permalink {pack, source}` and
//! `GET /permalink/<segment>` + `GET /p/<segment>`.
//!
//! Pins the plan acceptance criterion (docs/architecture-and-roadmap.md
//! §9.3): *"Local-first web UI … with shareable permalinks"* — the
//! playground state (pack + source) must be shareable as a URL the
//! service can restore. The service stays stateless: the permalink
//! encodes the state into the path itself (a versioned base64url
//! payload — no storage, no query strings), `POST /permalink` mints it
//! through the same guards the other routes speak (413/400/404), and
//! `GET /permalink/<segment>` restores it as the same wire JSON the
//! page bootstraps from. The codec is the single source of truth — the
//! browser never re-implements it; it only fetches.

use playground_server::{
    HTML_CONTENT_TYPE, JSON_CONTENT_TYPE, Method, Registry, Request, Response, route,
};

/// A request through the pure router.
fn req(method: Method, path: &str, body: &str) -> Response {
    let registry = Registry::reference();
    route(
        &registry,
        1 << 16,
        &Request {
            method,
            path: path.to_owned(),
            body: body.as_bytes().to_vec(),
        },
    )
}

/// Mint a permalink for `pack` + `source`.
fn mint(pack: &str, source: &str) -> Response {
    req(
        Method::Post,
        "/permalink",
        &format!(r#"{{"pack":"{pack}","source":{source:?}}}"#),
    )
}

/// The path segment a minted permalink carries.
fn segment(response: &Response) -> String {
    // `{"permalink": "/p/<segment>"}` — the segment is the last path
    // part, never containing `/` (base64url alphabet).
    let at = response
        .body
        .find("\"permalink\": \"/p/")
        .unwrap_or_else(|| panic!("no permalink in {}", response.body));
    let rest = &response.body[at + "\"permalink\": \"/p/".len()..];
    let end = rest
        .find('"')
        .unwrap_or_else(|| panic!("unterminated permalink in {}", response.body));
    rest[..end].to_owned()
}

#[test]
fn a_minted_permalink_round_trips_the_state() {
    let source = r#"{"name": "syntact", "rows": [1, 2]}"#;
    let minted = mint("json", source);
    assert_eq!(minted.status, 200, "{}", minted.body);
    assert_eq!(
        minted.content_type, JSON_CONTENT_TYPE,
        "the permalink route speaks JSON"
    );
    let seg = segment(&minted);
    assert!(!seg.contains('/'), "the segment is path-safe: {seg}");

    // Restoring gives the exact state the link was minted from — the
    // page bootstraps from these bytes and re-parses.
    let restored = req(Method::Get, &format!("/permalink/{seg}"), "");
    assert_eq!(restored.status, 200, "{}", restored.body);
    assert!(
        restored.body.contains("\"pack\": \"json\""),
        "{}",
        restored.body
    );
    assert!(
        restored
            .body
            .contains(&format!("\"source\": {}", serde_source(source))),
        "{}",
        restored.body
    );
}

/// The wire's JSON quoting of `source` (escape-aware, for pins).
fn serde_source(source: &str) -> String {
    let mut out = String::new();
    out.push('"');
    for ch in source.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            ch => out.push(ch),
        }
    }
    out.push('"');
    out
}

#[test]
fn the_same_state_mints_the_same_link_bytes() {
    let first = mint("json", "[1]");
    let again = mint("json", "[1]");
    assert_eq!(first.status, 200, "{}", first.body);
    // Same state → same bytes: the codec is deterministic, the link is
    // stable (two shares of one document never diverge).
    assert_eq!(first.body, again.body);
}

#[test]
fn the_permalink_page_is_the_playground_page() {
    let seg = segment(&mint("json", "[1]"));
    let page = req(Method::Get, &format!("/p/{seg}"), "");
    let root = req(Method::Get, "/", "");
    assert_eq!(page.status, 200, "{}", page.body);
    assert_eq!(page.content_type, HTML_CONTENT_TYPE);
    // Same self-contained page — the bootstrap reads the path, not a
    // different document.
    assert_eq!(page.body, root.body);
    assert!(page.body.starts_with("<!DOCTYPE html>"));
}

#[test]
fn utf8_and_empty_sources_round_trip() {
    for source in [
        "λ → λ",
        "",
        "line1\nline2\ttabbed \"quoted\"",
        "emoji 🦀 tree",
    ] {
        let minted = mint("json", source);
        assert_eq!(minted.status, 200, "{source:?}: {}", minted.body);
        let seg = segment(&minted);
        let restored = req(Method::Get, &format!("/permalink/{seg}"), "");
        assert_eq!(restored.status, 200, "{source:?}: {}", restored.body);
        assert!(
            restored
                .body
                .contains(&format!("\"source\": {}", serde_source(source))),
            "{source:?}: {}",
            restored.body
        );
    }
}

#[test]
fn a_minted_link_names_a_registered_pack() {
    let minted = mint("cobol", "1");
    assert_eq!(minted.status, 404, "{}", minted.body);
    // The same refusal the /parse route speaks: a permalink to a pack
    // the service cannot parse would be broken by construction.
    assert!(
        minted.body.contains("unknown pack: cobol"),
        "{}",
        minted.body
    );
}

#[test]
fn malformed_segments_are_named_refusals() {
    // Hand-decoded vectors over the versioned payload
    // `[version][pack_len u16][pack][source]`:
    // - "notbase64!" — a char outside the base64url alphabet;
    // - "a" — 6 bits = 0 bytes (no payload at all);
    // - "AQ" — 1 byte: the version without the pack length;
    // - "AAAB" — [0, 0, 1]: version 0, never issued;
    // - "Af__" — [1, 0xFF, 0xFF]: the pack length overruns the payload.
    let cases: [(&str, &str); 5] = [
        ("notbase64!", "invalid base64url"),
        ("a", "truncated payload"),
        ("AQ", "truncated payload"),
        ("AAAB", "unsupported version"),
        ("Af__", "pack length out of range"),
    ];
    for (seg, expected) in cases {
        let restored = req(Method::Get, &format!("/permalink/{seg}"), "");
        assert_eq!(restored.status, 400, "{seg}: {}", restored.body);
        assert!(
            restored.body.contains(expected),
            "{seg}: expected {expected} in {}",
            restored.body
        );
    }
}

#[test]
fn a_restored_link_to_an_unregistered_pack_is_a_named_refusal() {
    // A decodable payload whose pack the registry does not carry: the
    // restore route refuses exactly like /parse (a link to a pack the
    // service cannot parse is broken by construction — never a silent
    // empty restore). The segment comes from the codec itself (the
    // unit under test), not a hand-copied constant.
    let seg = playground_server::wire::encode_permalink("Not", "");
    let restored = req(Method::Get, &format!("/permalink/{seg}"), "");
    assert_eq!(restored.status, 404, "{}", restored.body);
    assert!(
        restored.body.contains("unknown pack: Not"),
        "{}",
        restored.body
    );
}

#[test]
fn empty_and_oversize_paths_are_refused() {
    // Empty segment: no link at all.
    assert_eq!(req(Method::Get, "/permalink/", "").status, 404);
    assert_eq!(req(Method::Get, "/p/", "").status, 404);
    assert_eq!(req(Method::Get, "/p", "").status, 404);

    // Oversize mint body: the shared 413 guard.
    let registry = Registry::reference();
    let resp = route(
        &registry,
        16,
        &Request {
            method: Method::Post,
            path: "/permalink".to_owned(),
            body: br#"{"pack":"json","source":"[1, 2, 3, 4, 5, 6, 7, 8, 9, 10]"}"#.to_vec(),
        },
    );
    assert_eq!(resp.status, 413, "{}", resp.body);
    assert_eq!(resp.body, "{\"error\":\"request body too large\"}");
}

#[test]
fn the_routes_refuse_wrong_methods() {
    // GET /permalink (the mint route is POST-only).
    let resp = req(Method::Get, "/permalink", "");
    assert_eq!(resp.status, 405, "{}", resp.body);
    assert_eq!(resp.body, "{\"error\":\"method not allowed\"}");

    // POST to the page and restore routes.
    let seg = segment(&mint("json", "[1]"));
    let resp = req(Method::Post, &format!("/p/{seg}"), "{}");
    assert_eq!(resp.status, 405, "{}", resp.body);
    let resp = req(Method::Post, &format!("/permalink/{seg}"), "{}");
    assert_eq!(resp.status, 405, "{}", resp.body);

    // Malformed bodies on the mint route: the shared 400.
    for body in ["not json", r#"{"pack":"json"}"#] {
        let resp = req(Method::Post, "/permalink", body);
        assert_eq!(resp.status, 400, "{body} -> {}", resp.body);
        assert_eq!(resp.body, "{\"error\":\"malformed request body\"}");
    }
}
