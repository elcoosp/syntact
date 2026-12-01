//! Example: the playground's parse-state trace endpoint — §9.3's
//! pane-list *"parse-state trace overlay"*, the last pane the web UI's
//! slice notes left unfilled ("it appears when the service grows the
//! per-pack automaton facet its wire needs").
//!
//! `POST /trace {pack, source}` drives the pack's registered shadow
//! automaton (§7.4's parse states — the harness trace fixture, the
//! only per-pack automaton in the tree) over the source's token feed
//! and returns the positional decision trace: every `(byte range,
//! state, token)` row, the verdict, and — on rejection — the offset,
//! state, and expected set. The route is a pure function, so the
//! example drives it without sockets.
//!
//! Run: `cargo run -p cli --example parse_state_trace`

use playground_server::{Method, Registry, Request, route};

fn main() {
    let registry = Registry::reference();
    let request = |pack: &str, source: &str| Request {
        method: Method::Post,
        path: "/trace".to_owned(),
        body: format!(r#"{{"pack":"{pack}","source":{source:?}}}"#).into_bytes(),
    };

    // 1. An accepted document: every decision the machine made, mapped
    //    back to the byte range it consulted, in decision order.
    let response = route(&registry, 1 << 16, &request("json", "{\"a\": 1}"));
    println!("POST /trace (json, accepted) -> {}", response.status);
    println!("{}", response.body);

    // 2. A rejection: the machine stops at the offending token and the
    //    §7.4 expected set names what the state would have taken.
    let response = route(&registry, 1 << 16, &request("json", "{\"a\" 1}"));
    println!("\nPOST /trace (json, rejected) -> {}", response.status);
    println!("{}", response.body);

    // 3. The named refusal: only the JSON pack carries a registered
    //    automaton today; the other nine refuse instead of tracing an
    //    automaton they do not have.
    let response = route(&registry, 1 << 16, &request("csv", "a,b"));
    println!("\nPOST /trace (csv) -> {}", response.status);
    println!("{}", response.body);
}
