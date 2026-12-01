//! Criterion suite for the playground lex-mode seam (roadmap §9.3's
//! *"lexer mode stack"* pane + the endpoint that feeds it): the
//! per-request work `POST /lex` adds to the service — the mode-lexer
//! scan + deterministic render round trip over a quoted-heavy CSV
//! fixture (escapes and line-spanning quotes exercise the push/pop
//! transitions), the JSON-pack named-refusal path (no facet), and the
//! wire serialization. Criterion defaults — trends only; the service
//! is stateless and std-only.

use std::hint::black_box;

use criterion::{Criterion, criterion_group, criterion_main};

use playground_server::{Method, Request, route, serialize_response};

/// The CSV request body: quoted fields with `""` escapes and a
/// line-spanning quote — every mode-stack transition on one fixture.
const CSV_BODY: &str = r#"{"pack":"csv","source":"name,note\n\"plain\",\"\nspanning\n\"\"quoted\"\"\"\nlast,\"\"\"\"\n"}"#;
/// The JSON request body: the pack declares no mode model — the
/// refusal path (named, never an empty stack).
const JSON_BODY: &str = r#"{"pack":"json","source":"{\"a\": 1}"}"#;

fn request(body: &str) -> Request {
    Request {
        method: Method::Post,
        path: "/lex".to_owned(),
        body: body.as_bytes().to_vec(),
    }
}

fn playground_lex(c: &mut Criterion) {
    let registry = pack_registry::PackRegistry::reference();

    // The full endpoint round trip: facet lookup, mode-lexer scan,
    // deterministic render.
    c.bench_function("playground_lex/route_quoted_csv", |b| {
        b.iter(|| {
            route(
                black_box(&registry),
                64 * 1024,
                black_box(&request(CSV_BODY)),
            )
        });
    });

    // The refusal path: a pack without the facet is a named 400 (the
    // guard cost, no scan).
    c.bench_function("playground_lex/route_no_facet_refusal", |b| {
        b.iter(|| {
            route(
                black_box(&registry),
                64 * 1024,
                black_box(&request(JSON_BODY)),
            )
        });
    });

    // The wire serialization of a filled timeline.
    c.bench_function("playground_lex/serialize_response", |b| {
        let response = route(&registry, 64 * 1024, &request(CSV_BODY));
        b.iter(|| serialize_response(black_box(&response)));
    });
}

criterion_group!(benches, playground_lex);
criterion_main!(benches);
