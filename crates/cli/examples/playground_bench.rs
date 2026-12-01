//! Example: the playground's bench-button endpoint — §9.3's pane-list
//! *"bench button"*, the pane the web UI's doc comment listed as
//! unfillable ("a pane the wire still cannot fill … appears when the
//! service grows the endpoint that feeds it").
//!
//! `POST /bench {pack, source}` measures the pack's own reference parse
//! over the pasted source — the median full-parse cost per byte and the
//! median events→green tree-build cost per node (the two §10.1 rows the
//! pack-registry seam can measure honestly; the budget *verdicts* stay
//! with `syntact bench`) — plus the recovery verdict, token/node counts,
//! and the §3.3 losslessness gate. The route is a pure function, so the
//! example drives it without sockets — the same bytes the browser pane
//! renders.
//!
//! Run: `cargo run -p cli --example playground_bench`

use playground_server::{Method, Registry, Request, route};

fn main() {
    let registry = Registry::reference();

    // 1. The measured report over the JSON pack: the deterministic
    //    document facts plus the two medians (values vary by host —
    //    the shape never does).
    let request = |pack: &str, source: &str| Request {
        method: Method::Post,
        path: "/bench".to_owned(),
        body: format!(r#"{{"pack":"{pack}","source":{source:?}}}"#).into_bytes(),
    };

    let response = route(
        &registry,
        1 << 16,
        &request("json", r#"{"name": "syntact", "rows": [1, 2]}"#),
    );
    println!("POST /bench (json) -> {}", response.status);
    println!("{}", response.body);

    // 2. Every registered pack measures — the community packs ride the
    //    same seam (this one is the markdown pack's fence scanner).
    let response = route(
        &registry,
        1 << 16,
        &request("markdown", "# title\n\n```json\n[1]\n```\n"),
    );
    println!("POST /bench (markdown) -> {}", response.status);
    println!("{}", response.body);

    // 3. The named refusals: an unknown pack never silently measures.
    let response = route(&registry, 1 << 16, &request("cobol", "1"));
    println!("POST /bench (cobol) -> {}", response.status);
    println!("{}", response.body);
}
