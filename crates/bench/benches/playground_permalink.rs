//! Criterion suite for the permalink seam (roadmap §9.3's *"shareable
//! permalinks"*): the per-request work the pair adds to the service —
//! the mint round trip (`POST /permalink`: guards, pack check, encode,
//! render), the restore round trip (`GET /permalink/<segment>`: decode,
//! pack check, render), and the codec itself (encode+decode over a
//! 120-byte state — the per-share cost a busy pane pays on every
//! button press). Criterion defaults — trends only; the service is
//! stateless and std-only.

use std::hint::black_box;

use criterion::{Criterion, criterion_group, criterion_main};

use playground_server::{Method, Request, route};

/// The fixture state the suite shares.
const SOURCE: &str = r#"{"name": "syntact", "rows": [1, 2, 3]}"#;

fn playground_permalink(c: &mut Criterion) {
    let registry = pack_registry::PackRegistry::reference();

    // The mint round trip over the JSON fixture document.
    let mint = Request {
        method: Method::Post,
        path: "/permalink".to_owned(),
        body: format!(r#"{{"pack":"json","source":{SOURCE:?}}}"#).into_bytes(),
    };
    c.bench_function("playground_permalink/route_mint", |b| {
        b.iter(|| route(black_box(&registry), 64 * 1024, black_box(&mint)));
    });

    // The restore round trip over the minted segment.
    let response = route(&registry, 64 * 1024, &mint);
    assert_eq!(response.status, 200, "{}", response.body);
    let at = response
        .body
        .find("\"permalink\": \"/p/")
        .expect("minted permalink");
    let rest = &response.body[at + "\"permalink\": \"/p/".len()..];
    let seg = rest[..rest.find('"').expect("unterminated permalink")].to_owned();
    let restore = Request {
        method: Method::Get,
        path: format!("/permalink/{seg}"),
        body: Vec::new(),
    };
    c.bench_function("playground_permalink/route_restore", |b| {
        b.iter(|| route(black_box(&registry), 64 * 1024, black_box(&restore)));
    });

    // The codec itself: encode + decode over the fixture state.
    c.bench_function("playground_permalink/codec_round_trip", |b| {
        b.iter(|| {
            let seg =
                playground_server::wire::encode_permalink(black_box("json"), black_box(SOURCE));
            let state = playground_server::wire::decode_permalink(black_box(&seg));
            debug_assert!(state.is_ok());
        });
    });
}

criterion_group!(benches, playground_permalink);
criterion_main!(benches);
