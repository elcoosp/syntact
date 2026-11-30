//! Criterion suite for the playground web UI seam (roadmap §9.3): the
//! per-request work `GET /` adds to the service — routing the page
//! arm (the static string hand-off) and wire serialization with the
//! page's `Content-Type`. Criterion defaults — trends only; the page
//! is a `&'static str`, so the arm's cost is the body copy.
//!
//! Run-fast config — budgets are enforced by dhat-counted tests, benches
//! exist to watch trends.

use std::hint::black_box;

use criterion::{Criterion, criterion_group, criterion_main};

use playground_server::{JSON_CONTENT_TYPE, Method, Request, Response, route, serialize_response};

fn playground_ui(c: &mut Criterion) {
    let registry = pack_registry::PackRegistry::reference();
    let page_request = Request {
        method: Method::Get,
        path: "/".to_owned(),
        body: Vec::new(),
    };

    c.bench_function("playground_ui/route_page", |b| {
        b.iter(|| route(black_box(&registry), 64 * 1024, black_box(&page_request)));
    });

    c.bench_function("playground_ui/serialize_page_response", |b| {
        let response = route(&registry, 64 * 1024, &page_request);
        b.iter(|| serialize_response(black_box(&response)));
    });

    // The JSON hand-off beside it: the content-type field rides the
    // same struct for both classes of route.
    c.bench_function("playground_ui/serialize_json_response", |b| {
        let response = Response {
            status: 200,
            content_type: JSON_CONTENT_TYPE,
            body: "{\"packs\":[\"json\"]}".to_owned(),
        };
        b.iter(|| serialize_response(black_box(&response)));
    });
}

criterion_group!(benches, playground_ui);
criterion_main!(benches);
