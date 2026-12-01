//! Playground web UI tests (roadmap §9.3 TDD: *"Local-first web UI …
//! Panes: source, tokens, CST (with trivia/error nodes) … The
//! playground is also the project's marketing surface."*).
//!
//! Plan line pinned (§9.3): *"Local-first web UI"* — issue 038 scoped
//! the playground to the HTTP parse service (`GET /packs`, `POST
//! /parse`) and grep-verified no `text/html` anywhere; `GET /` was a
//! 404 and the "web UI" in the README row was aspiration. This suite
//! pins the page: `GET /` serves a self-contained HTML page (inline
//! CSS and JS, no build step, no external assets) whose panes consume
//! exactly the wire protocol the service already speaks — the pack
//! roster, the token list, the CST with ERROR-node marks, and the
//! recovery status.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use playground_server::{Method, Registry, Request, Server, route, serialize_response};

fn registry() -> Registry {
    Registry::reference()
}

fn get(path: &str) -> Request {
    Request {
        method: Method::Get,
        path: path.to_owned(),
        body: Vec::new(),
    }
}

#[test]
fn get_root_serves_the_playground_page() {
    let resp = route(&registry(), 1024, &get("/"));
    assert_eq!(resp.status, 200);
    assert_eq!(resp.content_type, "text/html; charset=utf-8");
    assert!(
        resp.body.starts_with("<!DOCTYPE html>"),
        "{}",
        &resp.body[..60]
    );
}

#[test]
fn the_page_carries_the_plan_panes() {
    let resp = route(&registry(), 1024, &get("/"));
    let page = &resp.body;
    // §9.3's pane set: source, tokens, CST with ERROR marks, the
    // recovery status, the query matcher, the bench report, the lexer
    // mode stack, and the parse-state trace overlay — each a distinct
    // pane.
    for marker in [
        "pack-picker",
        "source-pane",
        "tokens-pane",
        "tree-pane",
        "status-pane",
        "query-pane",
        "matches-pane",
        "bench-pane",
        "bench-report",
        "modes-pane",
        "mode-stack",
        "trace-pane",
        "state-trace",
    ] {
        assert!(page.contains(marker), "pane `{marker}` missing: {page}");
    }
}

#[test]
fn the_page_consumes_the_wire_protocol() {
    let resp = route(&registry(), 1024, &get("/"));
    let page = &resp.body;
    // The page drives the endpoints the service serves — the parse
    // service plus the §9.3 query-matcher endpoint that feeds the
    // query pane, the §9.3 bench-button endpoint that feeds the bench
    // pane, the §9.3 lexer-mode-stack endpoint that feeds the modes
    // pane, and the §9.3 parse-state trace endpoint that feeds the
    // trace pane.
    assert!(page.contains("'/packs'"), "pack roster fetch: {page}");
    assert!(page.contains("'/parse'"), "parse fetch: {page}");
    assert!(page.contains("'/query'"), "query fetch: {page}");
    assert!(page.contains("'/bench'"), "bench fetch: {page}");
    assert!(page.contains("'/lex'"), "lex-mode fetch: {page}");
    assert!(page.contains("'/trace'"), "state-trace fetch: {page}");
    // The §9.3 permalink pair: the share button mints through
    // POST /permalink, an opened link bootstraps from
    // GET /permalink/<segment> at /p/<segment>.
    assert!(page.contains("'/permalink'"), "permalink fetch: {page}");
    assert!(page.contains("'/p/'"), "permalink bootstrap: {page}");
    // ERROR nodes come back as `"error": true` in the tree JSON; the
    // tree pane marks them (§9.3's "with trivia/error nodes" — the
    // wire has no trivia, so the ERROR mark is the honest half).
    assert!(page.contains("error"), "ERROR-node mark: {page}");
}

#[test]
fn the_page_is_self_contained() {
    // Std-only service, no build step: no external scripts, styles, or
    // images — the page parses offline (the "local-first" half).
    let resp = route(&registry(), 1024, &get("/"));
    let page = &resp.body;
    assert!(!page.contains("<script src="), "external script: {page}");
    assert!(!page.contains("<link "), "external stylesheet: {page}");
    assert!(!page.contains("https://"), "remote asset: {page}");
    assert!(page.contains("<style>"), "inline styles: {page}");
    assert!(page.contains("<script>"), "inline script: {page}");
}

#[test]
fn json_routes_keep_their_content_type() {
    let packs = route(&registry(), 1024, &get("/packs"));
    assert_eq!(packs.content_type, "application/json");
    let not_found = route(&registry(), 1024, &get("/nope"));
    assert_eq!(not_found.status, 404);
    assert_eq!(not_found.content_type, "application/json");
}

#[test]
fn the_wire_carries_the_page_content_type() {
    let resp = route(&registry(), 1024, &get("/"));
    let wire = serialize_response(&resp);
    let text = String::from_utf8(wire).expect("utf8");
    assert!(
        text.starts_with("HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\n"),
        "{text}"
    );
}

#[test]
fn the_page_serves_over_a_real_socket() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    let addr = listener.local_addr().expect("addr");
    let shutdown = Arc::new(AtomicBool::new(false));
    let server = Server {
        registry: registry(),
        max_body: 1024,
        shutdown: Arc::clone(&shutdown),
        poll: Duration::from_millis(2),
    };
    let handle = std::thread::spawn(move || server.serve(&listener));

    let mut stream = TcpStream::connect(addr).expect("connect");
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .expect("timeout");
    stream
        .write_all(b"GET / HTTP/1.1\r\nContent-Length: 0\r\n\r\n")
        .expect("write");
    let mut buf = Vec::new();
    stream.read_to_end(&mut buf).expect("read to close");
    let text = String::from_utf8(buf).expect("utf8");
    assert!(text.contains("Content-Type: text/html"), "{text}");
    assert!(text.contains("<!DOCTYPE html>"), "{text}");

    shutdown.store(true, Ordering::Relaxed);
    assert!(handle.join().expect("join").is_ok());
}
