//! Criterion suite for the playground query-matcher seam (roadmap
//! §9.3's *"query matcher"* pane + the endpoint that feeds it): the
//! per-request work `POST /query` adds to the service — the full
//! round trip (pack parse → stream pack → query compile against the
//! pack's kind space → pull-cursor match → deterministic render), the
//! wildcard-probe shape (every node matches, the §11.1.5e probe's
//! cost), and the wire serialization. Criterion defaults — trends
//! only; the service is stateless and std-only.

use std::hint::black_box;

use criterion::{Criterion, criterion_group, criterion_main};

use playground_server::{Method, Request, route, serialize_response};

/// The query request body for `query_text` over the JSON fixture.
fn body(query_text: &str) -> Vec<u8> {
    format!(
        r#"{{"pack":"json","source":"{{\"name\": \"syntact\", \"rows\": [1, 2, 3]}}","query":{query_text:?}}}"#
    )
    .into_bytes()
}

fn request(query_text: &str) -> Request {
    Request {
        method: Method::Post,
        path: "/query".to_owned(),
        body: body(query_text),
    }
}

fn playground_query(c: &mut Criterion) {
    let registry = pack_registry::PackRegistry::reference();

    // The full endpoint round trip: parse, pack, compile, match, render.
    c.bench_function("playground_query/route_pair_probe", |b| {
        b.iter(|| {
            route(
                black_box(&registry),
                64 * 1024,
                black_box(&request("(pair @p)")),
            )
        });
    });

    // The wildcard probe: every node matches and binds — the cursor's
    // upper-body cost on the same fixture (the §11.1.5e probe shape).
    c.bench_function("playground_query/route_wildcard_probe", |b| {
        b.iter(|| {
            route(
                black_box(&registry),
                64 * 1024,
                black_box(&request("( _ @n )")),
            )
        });
    });

    // The wire serialization of a filled match list.
    c.bench_function("playground_query/serialize_response", |b| {
        let response = route(&registry, 64 * 1024, &request("(pair @p)"));
        b.iter(|| serialize_response(black_box(&response)));
    });
}

criterion_group!(benches, playground_query);
criterion_main!(benches);
