//! Criterion suite for the playground parse-state trace seam (roadmap
//! §9.3's *"parse-state trace overlay"* pane + the endpoint that feeds
//! it): the per-request work `POST /trace` adds to the service — the
//! lexing, the §7.4 table-machine walk with positional recording, and
//! the deterministic render over a nested JSON fixture, the rejection
//! path (offset + expected-set extraction), and the wire serialization.
//! Criterion defaults — trends only; the service is stateless and
//! std-only.

use std::hint::black_box;

use criterion::{Criterion, criterion_group, criterion_main};

use playground_server::{Method, Request, route, serialize_response};

/// The JSON request body: a nested object/array fixture — every state
/// decision the machine makes rides one trace.
const JSON_BODY: &str =
    r#"{"pack":"json","source":"{\"name\": \"syntact\", \"rows\": [1, 2, {\"deep\": true}] }"}"#;
/// The CSV request body: no registered automaton — the refusal path
/// (named, never a silently empty trace).
const CSV_BODY: &str = r#"{"pack":"csv","source":"a,b\n"}"#;

fn request(body: &str) -> Request {
    Request {
        method: Method::Post,
        path: "/trace".to_owned(),
        body: body.as_bytes().to_vec(),
    }
}

fn playground_trace(c: &mut Criterion) {
    let registry = pack_registry::PackRegistry::reference();

    // The full endpoint round trip: facet lookup, scan, table-machine
    // walk with the positional recorder, deterministic render.
    c.bench_function("playground_trace/route_nested_json", |b| {
        b.iter(|| {
            route(
                black_box(&registry),
                64 * 1024,
                black_box(&request(JSON_BODY)),
            )
        });
    });

    // The refusal path: a pack without the facet is a named 400.
    c.bench_function("playground_trace/route_no_facet_refusal", |b| {
        b.iter(|| {
            route(
                black_box(&registry),
                64 * 1024,
                black_box(&request(CSV_BODY)),
            )
        });
    });

    // The wire serialization of a filled decision list.
    c.bench_function("playground_trace/serialize_response", |b| {
        let response = route(&registry, 64 * 1024, &request(JSON_BODY));
        b.iter(|| serialize_response(black_box(&response)));
    });
}

criterion_group!(benches, playground_trace);
criterion_main!(benches);
