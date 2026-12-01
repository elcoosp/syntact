//! Example: the playground's lex-mode endpoint — §9.3's pane-list
//! *"lexer mode stack"*, the second pane the web UI's slice notes left
//! unfilled ("the trace overlay and mode stack wait on automaton and
//! lex-mode facets the registry does not carry yet").
//!
//! `POST /lex {pack, source}` runs the pack's own lex-mode facet — the
//! CSV pack's declared csv/quoted modes over the `lexgen::ModeLexer`
//! (issue 022's engine) — and returns the deterministic mode-stack
//! timeline the pane renders. A pack without a mode model refuses by
//! name; the route is a pure function, so the example drives it
//! without sockets.
//!
//! Run: `cargo run -p cli --example lex_modes`

use playground_server::{Method, Registry, Request, route};

fn main() {
    let registry = Registry::reference();

    // 1. The CSV pack's mode stack: quoted fields (with `""` escapes
    //    and a line-spanning quote) are pushed-mode runs at depth 2;
    //    everything else stays in the base mode.
    let request = |pack: &str, source: &str| Request {
        method: Method::Post,
        path: "/lex".to_owned(),
        body: format!(r#"{{"pack":"{pack}","source":{source:?}}}"#).into_bytes(),
    };
    let response = route(&registry, 1 << 16, &request("csv", "a,\"b\nc\",d\n"));
    println!("POST /lex (csv) -> {}", response.status);
    println!("{}", response.body);

    // 2. The named refusal: JSON has no mode model, so the pane's data
    //    does not exist for it — never an empty stack rendered as if
    //    it were data.
    let response = route(&registry, 1 << 16, &request("json", "{\"a\": 1}"));
    println!("\nPOST /lex (json) -> {}", response.status);
    println!("{}", response.body);
}
