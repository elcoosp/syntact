//! Criterion suite for the playground bench-button seam (roadmap §9.3's
//! *"bench button"* pane + the endpoint that feeds it): the per-request
//! work `POST /bench` adds to the service — the full round trip (one
//! untimed structural parse, then 64 timed parses and 64 timed
//! events→green builds folded into the median report, deterministically
//! rendered), and the wire serialization of the filled report. Criterion
//! defaults — trends only; the service is stateless and std-only.

use std::hint::black_box;

use criterion::{Criterion, criterion_group, criterion_main};

use playground_server::{Method, Request, route, serialize_response};

/// The bench request for the JSON fixture document.
fn request() -> Request {
    Request {
        method: Method::Post,
        path: "/bench".to_owned(),
        body: br#"{"pack":"json","source":"{\"name\": \"syntact\", \"rows\": [1, 2, 3]}"}"#
            .to_vec(),
    }
}

fn playground_bench(c: &mut Criterion) {
    let registry = pack_registry::PackRegistry::reference();

    // The full endpoint round trip: the untimed structural pass, the
    // 64-run parse median, the 64-run tree-build median, the render.
    c.bench_function("playground_bench/route_json_report", |b| {
        b.iter(|| route(black_box(&registry), 64 * 1024, black_box(&request())));
    });

    // The wire serialization of a filled report.
    c.bench_function("playground_bench/serialize_response", |b| {
        let response = route(&registry, 64 * 1024, &request());
        assert_eq!(response.status, 200, "{}", response.body);
        b.iter(|| serialize_response(black_box(&response)));
    });
}

criterion_group!(benches, playground_bench);
criterion_main!(benches);
