//! The bench-button endpoint (TDD): `POST /bench {pack, source}`.
//!
//! Pins the plan acceptance criterion (docs/architecture-and-roadmap.md
//! §9.3's pane list): *"Panes: … bench button"* — the pane the web
//! UI's doc comment lists as unfillable ("A pane the wire still cannot
//! fill (parse-state trace overlay, lexer mode stack, bench button) is
//! not stubbed — it appears when the service grows the endpoint that
//! feeds it"). This is that endpoint: it measures the pack's own
//! reference parse over the pasted source — the median full-parse cost
//! per byte and the median events→green tree-build cost per node (the
//! two §10.1 rows the pack-registry seam can measure honestly; the
//! budget *verdicts* stay with `syntact bench`, §9.1 row 4) — plus the
//! recovery verdict, the token/node counts, and the losslessness
//! sanity gate (§3.3's invariant: a bench on a non-lossless parse is a
//! failure). The response is deterministic JSON in shape (fixed field
//! order); the measured medians vary by host, so the suite pins their
//! sanity bounds and the deterministic fields, never median values.

use playground_server::{JSON_CONTENT_TYPE, Method, Registry, Request, Response, route};

/// The fixture source the suite measures (the query suite's document).
const SOURCE: &str = r#"{"name": "syntact", "rows": [1, 2]}"#;

/// A `/bench` request through the pure router.
fn bench(body: &str) -> Response {
    let registry = Registry::reference();
    route(
        &registry,
        1 << 16,
        &Request {
            method: Method::Post,
            path: "/bench".to_owned(),
            body: body.as_bytes().to_vec(),
        },
    )
}

/// The fixture request body.
fn bench_body() -> String {
    format!(r#"{{"pack":"json","source":{SOURCE:?}}}"#)
}

/// The response's field keys, in the order they must appear (the wire
/// contract's fixed field order — the deterministic shape, independent
/// of the measured medians).
const BENCH_FIELDS: [&str; 9] = [
    "\"pack\"",
    "\"ok\"",
    "\"bytes\"",
    "\"tokens\"",
    "\"nodes\"",
    "\"iters\"",
    "\"parse_ns_per_byte\"",
    "\"tree_ns_per_node\"",
    "\"lossless\"",
];

#[test]
fn the_bench_button_endpoint_measures_the_pack_parse() {
    let body = bench_body();
    let resp = bench(&body);
    assert_eq!(resp.status, 200, "{}", resp.body);
    assert_eq!(
        resp.content_type, JSON_CONTENT_TYPE,
        "the bench route speaks JSON"
    );

    // The deterministic fields pin the fixture document exactly.
    assert!(resp.body.contains("\"pack\": \"json\""), "{}", resp.body);
    assert!(resp.body.contains("\"ok\": true"), "{}", resp.body);
    assert!(
        resp.body.contains(&format!("\"bytes\": {}", SOURCE.len())),
        "{}",
        resp.body
    );
    // The reference JSON parse of the fixture, as the pack's own stream
    // reports it (root + object + two pairs + array = 5 nodes; 18 token
    // leaves in the pack's tokenization).
    assert!(resp.body.contains("\"tokens\": 18"), "{}", resp.body);
    assert!(resp.body.contains("\"nodes\": 5"), "{}", resp.body);
    assert!(
        resp.body
            .contains(&format!("\"iters\": {}", playground_server::BENCH_ITERS)),
        "{}",
        resp.body
    );
    assert!(resp.body.contains("\"lossless\": true"), "{}", resp.body);
}

#[test]
fn the_measured_medians_carry_sanity_bounds() {
    let resp = bench(&bench_body());
    assert_eq!(resp.status, 200, "{}", resp.body);
    // Medians vary by host, so the suite pins bounds, never values:
    // both rows are positive finite ns costs (a zero or negative
    // median would mean the timer never ran — the bench would lie).
    for field in ["\"parse_ns_per_byte\"", "\"tree_ns_per_node\""] {
        let value = field_value(&resp.body, field);
        let parsed: f64 = value
            .parse()
            .unwrap_or_else(|_| panic!("{field} must be a JSON number, got {value}"));
        assert!(parsed > 0.0, "{field} must be positive, got {parsed}");
        assert!(parsed.is_finite(), "{field} must be finite, got {parsed}");
    }
}

#[test]
fn the_field_order_is_fixed_across_runs() {
    let first = bench(&bench_body());
    let again = bench(&bench_body());
    assert_eq!(first.status, 200, "{}", first.body);
    // Same request → same deterministic shape: the field keys appear
    // in one fixed order in both bodies, strictly increasing.
    for resp in [&first, &again] {
        let mut last = 0usize;
        for field in BENCH_FIELDS {
            let at = resp
                .body
                .find(field)
                .unwrap_or_else(|| panic!("{field} missing from {}", resp.body));
            assert!(at > last, "{field} out of order in {}", resp.body);
            last = at;
        }
    }
}

#[test]
fn get_bench_is_a_method_refusal() {
    let registry = Registry::reference();
    let resp = route(
        &registry,
        1 << 16,
        &Request {
            method: Method::Get,
            path: "/bench".to_owned(),
            body: Vec::new(),
        },
    );
    assert_eq!(resp.status, 405, "{}", resp.body);
    assert_eq!(resp.content_type, JSON_CONTENT_TYPE);
    assert_eq!(resp.body, "{\"error\":\"method not allowed\"}");
}

#[test]
fn an_unknown_pack_is_a_named_refusal() {
    let resp = bench(r#"{"pack":"nosuch","source":"1"}"#);
    assert_eq!(resp.status, 404, "{}", resp.body);
    // The same refusal shape the /parse and /query routes speak: the
    // unknown name comes back, JSON-quoted.
    assert!(resp.body.contains("unknown pack: nosuch"), "{}", resp.body);
}

#[test]
fn an_oversize_body_is_a_content_refusal() {
    let registry = Registry::reference();
    let resp = route(
        &registry,
        16,
        &Request {
            method: Method::Post,
            path: "/bench".to_owned(),
            body: bench_body().into_bytes(),
        },
    );
    assert_eq!(resp.status, 413, "{}", resp.body);
    assert_eq!(resp.body, "{\"error\":\"request body too large\"}");
}

#[test]
fn a_malformed_body_is_a_bad_request() {
    for body in ["not json", r#"{"pack":"json"}"#, r#"{"source":"1"}"#] {
        let resp = bench(body);
        assert_eq!(resp.status, 400, "{body} -> {}", resp.body);
        assert_eq!(resp.body, "{\"error\":\"malformed request body\"}");
    }
}

#[test]
fn every_registered_pack_measures_lossless() {
    let registry = Registry::reference();
    for name in registry.names() {
        let body = format!(r#"{{"pack":"{name}","source":{SOURCE:?}}}"#);
        let resp = bench(&body);
        assert_eq!(resp.status, 200, "{name}: {}", resp.body);
        assert!(
            resp.body.contains("\"lossless\": true"),
            "{name}: recovery must keep the bench lossless — {}",
            resp.body
        );
        let parse = field_value(&resp.body, "\"parse_ns_per_byte\"");
        let parse: f64 = parse
            .parse()
            .unwrap_or_else(|_| panic!("{name}: parse median must be a number"));
        assert!(parse > 0.0, "{name}: parse median must be positive");
    }
}

/// The JSON number after `field` (the wire renders one number per key).
fn field_value(body: &str, field: &str) -> String {
    let at = body
        .find(field)
        .unwrap_or_else(|| panic!("{field} missing from {body}"));
    let rest = &body[at + field.len()..];
    let rest = rest.strip_prefix(": ").unwrap_or(rest);
    let end = rest.find([',', '\n']).unwrap_or(rest.len());
    rest[..end].trim().to_owned()
}
