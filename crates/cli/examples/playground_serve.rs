//! Example: the `syntact playground` parse service over loopback.
//!
//! `syntact playground` (roadmap §9.1 row 10, issue 038) is the local
//! web UI: bind a listener, print the ready banner, and serve
//! `GET /packs` + `POST /parse` through the shared pack registry
//! (issue 046) until the shutdown flag is set. This example drives the
//! library seam ([`cli::playground`]) end-to-end: it serves on an
//! ephemeral loopback port, issues one roster request and one parse
//! request over TCP, prints the responses, and stops the server via
//! the shutdown flag — the exact wire path the binary serves.
//!
//! Run: `cargo run -p cli --example playground_serve`

use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use cli::playground;

fn main() {
    // Bind an ephemeral loopback port and serve in the background.
    let listener = playground::bind(playground::DEFAULT_HOST, playground::DEFAULT_PORT)
        .expect("ephemeral loopback bind");
    let addr = listener.local_addr().expect("bound address");
    let shutdown = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&shutdown);
    let server = std::thread::spawn(move || {
        playground::serve(
            &listener,
            playground::DEFAULT_MAX_REQUEST,
            &flag,
            Duration::from_millis(1),
        )
    });

    // The banner the binary prints once the listener is bound.
    print!(
        "{}",
        playground::ready_banner(addr, pack_registry::PackRegistry::reference().len(), false)
    );

    // `GET /packs` — the ten-pack roster.
    let mut stream = TcpStream::connect(addr).expect("connect");
    stream
        .write_all(b"GET /packs HTTP/1.1\r\nHost: localhost\r\n\r\n")
        .expect("write roster request");
    let mut response = String::new();
    stream
        .read_to_string(&mut response)
        .expect("read roster response");
    println!("--- GET /packs ---\n{response}");

    // `POST /parse` — parse a document through the registry.
    let mut stream = TcpStream::connect(addr).expect("connect");
    let body = r#"{"pack":"json","source":"{\"name\": \"syntact\", \"n\": 42}"}"#;
    let request = format!(
        "POST /parse HTTP/1.1\r\nHost: localhost\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    stream
        .write_all(request.as_bytes())
        .expect("write parse request");
    let mut response = String::new();
    stream
        .read_to_string(&mut response)
        .expect("read parse response");
    println!("--- POST /parse ---\n{response}");

    // Stop the server through the shutdown seam.
    shutdown.store(true, Ordering::Relaxed);
    server
        .join()
        .expect("serve thread")
        .expect("serve until shutdown");
}
