//! Example: the playground's shareable permalinks — §9.3's *"Local-first
//! web UI … with shareable permalinks"*. The state (pack + source) is
//! encoded into the path itself: `POST /permalink {pack, source}` mints
//! the link, `GET /permalink/<segment>` restores it, and
//! `GET /p/<segment>` serves the page whose bootstrap re-parses. No
//! storage, no query strings — the link IS the state. The route is a
//! pure function, so the example drives it without sockets — the same
//! bytes the browser pane installs.
//!
//! Run: `cargo run -p cli --example playground_permalink`

use playground_server::{Method, Registry, Request, route};

fn main() {
    let registry = Registry::reference();

    // 1. Mint a permalink over the JSON fixture document: the link is
    //    deterministic — the same state always mints the same bytes.
    let mint = |pack: &str, source: &str| Request {
        method: Method::Post,
        path: "/permalink".to_owned(),
        body: format!(r#"{{"pack":"{pack}","source":{source:?}}}"#).into_bytes(),
    };

    let source = r#"{"name": "syntact", "rows": [1, 2]}"#;
    let response = route(&registry, 1 << 16, &mint("json", source));
    println!("POST /permalink -> {}", response.status);
    println!("{}", response.body);
    let again = route(&registry, 1 << 16, &mint("json", source));
    println!("same state, same link: {}", response.body == again.body);

    // 2. Restore the link: the exact state the page bootstraps from.
    let body = response.body;
    let at = body.find("\"permalink\": \"/p/").expect("minted permalink");
    let rest = &body[at + "\"permalink\": \"/p/".len()..];
    let seg = &rest[..rest.find('"').expect("unterminated permalink")];
    let restore = Request {
        method: Method::Get,
        path: format!("/permalink/{seg}"),
        body: Vec::new(),
    };
    let response = route(&registry, 1 << 16, &restore);
    println!("GET /permalink/{seg} -> {}", response.status);
    println!("{}", response.body);

    // 3. The named refusals: a broken link reports why, and a link to
    //    an unregistered pack is refused like /parse.
    let broken = Request {
        method: Method::Get,
        path: "/permalink/notbase64!".to_owned(),
        body: Vec::new(),
    };
    let response = route(&registry, 1 << 16, &broken);
    println!("GET /permalink/notbase64! -> {}", response.status);
    println!("{}", response.body);
    let foreign = Request {
        method: Method::Get,
        path: format!(
            "/permalink/{}",
            playground_server::wire::encode_permalink("Not", "")
        ),
        body: Vec::new(),
    };
    let response = route(&registry, 1 << 16, &foreign);
    println!("GET /permalink/<unregistered> -> {}", response.status);
    println!("{}", response.body);
}
