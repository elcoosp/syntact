//! Example: the playground's query-matcher endpoint — §9.3's pane-list
//! *"query matcher"*, the pane the web UI's first slice left unstubbed
//! ("a pane the wire cannot fill … appears when the service grows the
//! endpoint that feeds it").
//!
//! `POST /query {pack, source, query}` compiles the query text against
//! the pack's own kind space (the registry's `kind_names` facet — §7.8's
//! build-time kind validation: unknown kinds refuse with the span) and
//! runs the §7.8 pull cursor over the pack's event stream. The route is
//! a pure function, so the example drives it without sockets — the same
//! bytes the browser pane renders.
//!
//! Run: `cargo run -p cli --example playground_query`

use playground_server::{Method, Registry, Request, route};

fn main() {
    let registry = Registry::reference();
    let source = r#"{"name": "syntact", "rows": [1, 2]}"#;

    // 1. A named capture over the JSON pack: one match per `pair`,
    //    each listing its captures with names and source slices.
    let request = |query_text: &str| Request {
        method: Method::Post,
        path: "/query".to_owned(),
        body: format!(r#"{{"pack":"json","source":{source:?},"query":{query_text:?}}}"#)
            .into_bytes(),
    };

    let response = route(&registry, 1 << 16, &request("(pair @p)"));
    println!("POST /query (pair @p) -> {}", response.status);
    println!("{}", response.body);

    // 2. A child pattern: the object that contains a pair, with the
    //    inner pair captured.
    let response = route(&registry, 1 << 16, &request("(object (pair) @inner)"));
    println!(
        "\nPOST /query (object (pair) @inner) -> {}",
        response.status
    );
    println!("{}", response.body);

    // 3. The named refusals: an unknown kind and an unsupported
    //    predicate never silently match (§7.8's build-error contract).
    let response = route(&registry, 1 << 16, &request("(nosuchkind)"));
    println!("\nPOST /query (nosuchkind) -> {}", response.status);
    println!("{}", response.body);
    let response = route(&registry, 1 << 16, &request("(pair @p) (#frobnicate? @p)"));
    println!(
        "\nPOST /query (pair @p) (#frobnicate? @p) -> {}",
        response.status
    );
    println!("{}", response.body);
}
