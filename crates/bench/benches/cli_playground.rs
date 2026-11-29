//! Criterion suite for the `syntact playground` command seam (roadmap
//! §9.1 row 10, issue 038): the per-request work the command performs
//! once a listener is bound — routing (`POST /parse`, `GET /packs`) and
//! wire serialization — over the steady-state JSON corpus. Criterion
//! defaults — trends only; the accept loop itself is amortized.

use criterion::{Criterion, criterion_group, criterion_main};

use playground_server::wire::json_str;
use playground_server::{Method, Request, route, serialize_response};

fn cli_playground(c: &mut Criterion) {
    let registry = pack_registry::PackRegistry::reference();
    let body = format!(
        "{{\"pack\":\"json\",\"source\":{}}}",
        json_str(&bench::steady_state_document())
    );
    let parse_request = Request {
        method: Method::Post,
        path: "/parse".to_owned(),
        body: body.into_bytes(),
    };
    let packs_request = Request {
        method: Method::Get,
        path: "/packs".to_owned(),
        body: Vec::new(),
    };

    c.bench_function("cli_playground/route_parse_steady_state", |b| {
        b.iter(|| route(&registry, 64 * 1024, &parse_request));
    });

    c.bench_function("cli_playground/route_pack_roster", |b| {
        b.iter(|| route(&registry, 64 * 1024, &packs_request));
    });

    c.bench_function("cli_playground/serialize_parse_response", |b| {
        let response = route(&registry, 64 * 1024, &parse_request);
        b.iter(|| serialize_response(&response));
    });
}

criterion_group!(benches, cli_playground);
criterion_main!(benches);
