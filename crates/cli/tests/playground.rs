//! The `syntact playground` command gate (roadmap §9.1 row 10).
//!
//! Plan line pinned (§9.1 row 10): *"`syntact playground mylang.gir` —
//! local web UI"*. The command is the CLI consumer of the issue-038
//! parse service: bind a listener, print the ready banner, and serve
//! `GET /packs` + `POST /parse` through the shared pack registry until
//! the shutdown flag is set. These tests drive the library seam
//! ([`cli::playground`]) end-to-end over loopback — the binary serves
//! through exactly this seam behind argument parsing.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use cli::playground;

/// The test server polls the shutdown flag this often.
const POLL: Duration = Duration::from_millis(1);

/// One HTTP round-trip over loopback: write the request, read to EOF
/// (the service answers `Connection: close`).
fn roundtrip(addr: SocketAddr, request: &str) -> String {
    let mut stream = TcpStream::connect(addr).expect("connect");
    stream.write_all(request.as_bytes()).expect("write");
    stream.flush().expect("flush");
    let mut response = String::new();
    stream.read_to_string(&mut response).expect("read");
    response
}

/// A minimal `GET` request line set.
fn get(path: &str) -> String {
    format!("GET {path} HTTP/1.1\r\nHost: localhost\r\n\r\n")
}

/// A minimal `POST` with an exact `Content-Length`.
fn post(path: &str, body: &str) -> String {
    format!(
        "POST {path} HTTP/1.1\r\nHost: localhost\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    )
}

/// Serve the reference registry on an ephemeral port; returns the bound
/// address and the shutdown handle. The server thread ends when the
/// flag is set.
fn spawn_server() -> (SocketAddr, Arc<AtomicBool>) {
    let listener = playground::bind("127.0.0.1", 0).expect("ephemeral bind");
    let addr = listener.local_addr().expect("bound addr");
    let shutdown = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&shutdown);
    std::thread::spawn(move || {
        playground::serve(&listener, playground::DEFAULT_MAX_REQUEST, &flag, POLL)
    });
    (addr, shutdown)
}

#[test]
fn playground_serves_packs_and_parse_until_shutdown() {
    let (addr, shutdown) = spawn_server();

    // `GET /packs` lists the shared ten-pack roster (issue 046).
    let packs = roundtrip(addr, &get("/packs"));
    assert!(packs.starts_with("HTTP/1.1 200 OK"), "{packs}");
    assert!(packs.contains("\"packs\":["), "{packs}");
    for name in ["json", "toml", "ini", "csv", "markdown"] {
        assert!(packs.contains(name), "roster misses `{name}`: {packs}");
    }

    // `POST /parse` parses a document through the registry.
    let parsed = roundtrip(addr, &post("/parse", r#"{"pack":"json","source":"[1]"}"#));
    assert!(parsed.starts_with("HTTP/1.1 200 OK"), "{parsed}");
    assert!(parsed.contains("\"ok\": true"), "{parsed}");

    // Unknown routes and methods degrade per the issue-038 contract.
    let missing = roundtrip(addr, &get("/nope"));
    assert!(missing.starts_with("HTTP/1.1 404"), "{missing}");

    shutdown.store(true, Ordering::Relaxed);
}

#[test]
fn playground_rejects_oversized_bodies_with_413() {
    let (addr, shutdown) = spawn_server();

    // One byte past the bound → 413 (the issue-038 bounded-size gate).
    let body = format!("{{\"pack\":\"json\",\"source\":\"{}\"}}", "1".repeat(64));
    let oversized = roundtrip(
        addr,
        &post_with_bound("/parse", &body, playground::DEFAULT_MAX_REQUEST + 1),
    );
    assert!(oversized.starts_with("HTTP/1.1 413"), "{oversized}");

    shutdown.store(true, Ordering::Relaxed);
}

/// A `POST` whose declared `Content-Length` may exceed the real body
/// (the server answers 413 on the declared length before reading it).
fn post_with_bound(path: &str, body: &str, declared: usize) -> String {
    format!("POST {path} HTTP/1.1\r\nHost: localhost\r\nContent-Length: {declared}\r\n\r\n{body}")
}

#[test]
fn ready_banner_has_text_and_json_shapes() {
    let addr: SocketAddr = "127.0.0.1:8321".parse().expect("addr");

    let text = playground::ready_banner(addr, 10, false);
    assert!(text.contains("http://127.0.0.1:8321"), "{text}");
    assert!(text.contains("10"), "{text}");
    assert!(text.contains("GET /packs"), "{text}");
    assert!(text.contains("POST /parse"), "{text}");

    let json = playground::ready_banner(addr, 10, true);
    assert!(json.contains("\"ok\": true"), "{json}");
    assert!(json.contains("\"addr\": \"127.0.0.1:8321\""), "{json}");
    assert!(json.contains("\"packs\": 10"), "{json}");
}
