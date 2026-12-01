//! # playground-server — HTTP parse service (issue 038) + web UI (§9.3)
//!
//! A std-only parse service: `POST /parse {pack, source}` returns the
//! tokens and green tree as deterministic JSON, `GET /packs` lists the
//! registered packs, and `GET /` serves the self-contained playground
//! page ([`ui`], roadmap §9.3) that drives both JSON routes from a
//! browser. The router is a **pure function** — every routing,
//! dispatch, and serialization decision is testable without sockets;
//! the TCP layer (`serve`) is a thin accept loop with graceful
//! shutdown and bounded request sizes.
//!
//! ```no_run
//! use std::sync::atomic::AtomicBool;
//! use std::sync::Arc;
//! use playground_server::{Registry, Request, Method, route};
//!
//! let registry = Registry::reference();
//! let req = Request {
//!     method: Method::Post,
//!     path: "/parse".to_owned(),
//!     body: br#"{"pack":"json","source":"[1]"}"#.to_vec(),
//! };
//! let resp = route(&registry, 4096, &req);
//! assert_eq!(resp.status, 200);
//! assert!(resp.body.contains("\"ok\": true"), "{}", resp.body);
//! ```

pub mod http;
pub mod ui;
pub mod wire;

pub use http::{ReqError, Server, parse_request, serialize_response};

// The registry is the shared pack-registry seam (issue 046): one
// canonical ten-pack roster under this crate's original public names,
// so `/parse` reaches every shipped language (the playground used to
// register only seven — ini, csv, and markdown were unreachable).
pub use pack_registry::{PackEntry, PackRegistry as Registry};

/// `Content-Type` of the JSON routes (`/packs`, `/parse`).
pub const JSON_CONTENT_TYPE: &str = "application/json";

/// `Content-Type` of the playground page (`GET /`, roadmap §9.3).
pub const HTML_CONTENT_TYPE: &str = "text/html; charset=utf-8";

/// HTTP methods the router distinguishes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    /// `GET`
    Get,
    /// `POST`
    Post,
}

/// A parsed request (routing-relevant fields only).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    /// The method.
    pub method: Method,
    /// The path (no query string support — the service is stateless).
    pub path: String,
    /// The raw body bytes.
    pub body: Vec<u8>,
}

/// A routing decision: status, content type, and a deterministic body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Response {
    /// HTTP status code.
    pub status: u16,
    /// The body's `Content-Type` (`application/json` for the JSON
    /// routes, `text/html; charset=utf-8` for the page).
    pub content_type: &'static str,
    /// JSON or HTML body.
    pub body: String,
}

/// Route a request against the registry (pure; bounded body size).
#[must_use]
pub fn route(registry: &Registry, max_body: usize, req: &Request) -> Response {
    match (req.method, req.path.as_str()) {
        // Roadmap §9.3's local web UI: the self-contained page over the
        // same service (issue 038's parse API stays the only backend).
        (Method::Get, "/") => Response {
            status: 200,
            content_type: HTML_CONTENT_TYPE,
            body: ui::PAGE.to_owned(),
        },
        (Method::Get, "/packs") => Response {
            status: 200,
            content_type: JSON_CONTENT_TYPE,
            body: packs_json_body(&registry.names()),
        },
        (Method::Post, "/packs") | (Method::Get, "/parse" | "/query") => Response {
            status: 405,
            content_type: JSON_CONTENT_TYPE,
            body: "{\"error\":\"method not allowed\"}".to_owned(),
        },
        (Method::Post, "/parse") => route_parse(registry, max_body, req),
        // Roadmap §9.3's query-matcher pane: the endpoint that feeds it.
        // Compiles the query text against the pack's own kind space
        // (§7.8's build-time validation) and runs the §7.8 pull cursor
        // over the pack's event stream.
        (Method::Post, "/query") => route_query(registry, max_body, req),
        _ => Response {
            status: 404,
            content_type: JSON_CONTENT_TYPE,
            body: "{\"error\":\"not found\"}".to_owned(),
        },
    }
}

fn route_parse(registry: &Registry, max_body: usize, req: &Request) -> Response {
    if req.body.len() > max_body {
        return Response {
            status: 413,
            content_type: JSON_CONTENT_TYPE,
            body: "{\"error\":\"request body too large\"}".to_owned(),
        };
    }
    let Ok(body) = std::str::from_utf8(&req.body) else {
        return Response {
            status: 400,
            content_type: JSON_CONTENT_TYPE,
            body: "{\"error\":\"malformed request body\"}".to_owned(),
        };
    };
    let Ok((pack, source)) = wire::extract_pack_source(body) else {
        return Response {
            status: 400,
            content_type: JSON_CONTENT_TYPE,
            body: "{\"error\":\"malformed request body\"}".to_owned(),
        };
    };
    let Some(entry) = registry.get(&pack) else {
        let quoted = wire::json_str(&pack);
        return Response {
            status: 404,
            content_type: JSON_CONTENT_TYPE,
            body: format!(
                "{{\"error\":\"unknown pack: {}\"}}",
                &quoted[1..quoted.len() - 1]
            ),
        };
    };
    let tree = (entry.parse)(&source);
    Response {
        status: 200,
        content_type: JSON_CONTENT_TYPE,
        body: wire::render_parse(&pack, tree),
    }
}

/// The one refused Custom-predicate message — the service implements
/// the built-ins only (`eq?`/`not-eq?` compile to [`query::Predicate`]
/// variants; anything else would need a host closure the wire cannot
/// supply), so a foreign predicate is a named refusal, never a silent
/// always-false filter (the repo's never-silently-skip convention).
fn unsupported_predicate(name: &str) -> String {
    format!("unsupported predicate: #{name}? — the service implements the eq?/not-eq? built-ins")
}

fn route_query(registry: &Registry, max_body: usize, req: &Request) -> Response {
    if req.body.len() > max_body {
        return Response {
            status: 413,
            content_type: JSON_CONTENT_TYPE,
            body: "{\"error\":\"request body too large\"}".to_owned(),
        };
    }
    let Ok(body) = std::str::from_utf8(&req.body) else {
        return Response {
            status: 400,
            content_type: JSON_CONTENT_TYPE,
            body: "{\"error\":\"malformed request body\"}".to_owned(),
        };
    };
    let Ok((pack, source, query_text)) = wire::extract_pack_source_query(body) else {
        return Response {
            status: 400,
            content_type: JSON_CONTENT_TYPE,
            body: "{\"error\":\"malformed request body\"}".to_owned(),
        };
    };
    let Some(entry) = registry.get(&pack) else {
        let quoted = wire::json_str(&pack);
        return Response {
            status: 404,
            content_type: JSON_CONTENT_TYPE,
            body: format!(
                "{{\"error\":\"unknown pack: {}\"}}",
                &quoted[1..quoted.len() - 1]
            ),
        };
    };
    // The pack's own kind space resolves the query's kind names (§7.8's
    // build-time validation: unknown kinds refuse with the span).
    let resolver = PackKindResolver {
        names: entry.kind_names,
    };
    let compiled = match query::compile(&query_text, &resolver) {
        Ok(compiled) => compiled,
        Err(error) => {
            return named_refusal(
                400,
                &format!(
                    "bad query: {} at {}..{}",
                    error.message, error.span.start, error.span.end
                ),
            );
        }
    };
    // Foreign predicates refuse before any matching runs — the match
    // list must never depend on an unsupported filter's silence.
    if let Some(predicate) = compiled
        .predicates
        .iter()
        .find_map(|predicate| match predicate {
            query::Predicate::Custom { name, .. } => Some(name.as_str()),
            _ => None,
        })
    {
        return named_refusal(400, &unsupported_predicate(predicate));
    }
    // The pack's event stream is the matcher's input: no tree build,
    // the §7.8 "streaming query matcher" consumer's pull form.
    let (events, ranges, error_count) = (entry.parse_events)(&source);
    let Ok(output) = runtime_core::events::process(&events) else {
        return named_refusal(
            500,
            "pack stream defect: the event stream failed validation",
        );
    };
    let mut scratch = Vec::new();
    let mut cursor = query::QueryCursor::new(&compiled);
    let mut never: &mut query::PredicateFn = &mut |_, _| true;
    let matches = cursor.matches(&output, &ranges, &source, &mut scratch, &mut never);
    Response {
        status: 200,
        content_type: JSON_CONTENT_TYPE,
        body: wire::render_query(&pack, error_count > 0, &matches, &compiled.capture_names),
    }
}

fn named_refusal(status: u16, message: &str) -> Response {
    Response {
        status,
        content_type: JSON_CONTENT_TYPE,
        body: format!("{{\"error\":{}}}", wire::json_str(message)),
    }
}

/// The registry facet as a [`query::KindResolver`]: linear scan over
/// the pack's `kind_names` table (tens of entries — a scan is the
/// honest cost; no hash machinery for a playground request).
struct PackKindResolver<'a> {
    names: &'a [(&'static str, u16)],
}

impl query::KindResolver for PackKindResolver<'_> {
    fn resolve(&self, name: &str) -> Option<u16> {
        self.names
            .iter()
            .find(|(candidate, _)| *candidate == name)
            .map(|(_, id)| *id)
    }
}

fn packs_json_body(names: &[&str]) -> String {
    let mut out = String::from("{\"packs\":[");
    for (index, name) in names.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        out.push_str(&wire::json_str(name));
    }
    out.push_str("]}");
    out
}
