//! # playground-server — HTTP parse service (issue 038) + web UI (§9.3)
//!
//! A std-only parse service: `POST /parse {pack, source}` returns the
//! tokens and green tree as deterministic JSON, `POST /bench` measures
//! the pack's parse over the pasted source (§9.3's bench-button pane),
//! `GET /packs` lists the registered packs, and `GET /` serves the
//! self-contained playground page ([`ui`], roadmap §9.3) that drives
//! the JSON routes from a browser. The router is a **pure function** —
//! every routing, dispatch, and serialization decision is testable
//! without sockets; the TCP layer (`serve`) is a thin accept loop with
//! graceful shutdown and bounded request sizes.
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
        (Method::Post, "/packs")
        | (Method::Get, "/parse" | "/query" | "/bench" | "/lex" | "/trace" | "/permalink") => {
            Response {
                status: 405,
                content_type: JSON_CONTENT_TYPE,
                body: "{\"error\":\"method not allowed\"}".to_owned(),
            }
        }
        (Method::Post, "/parse") => route_parse(registry, max_body, req),
        // Roadmap §9.3's query-matcher pane: the endpoint that feeds it.
        // Compiles the query text against the pack's own kind space
        // (§7.8's build-time validation) and runs the §7.8 pull cursor
        // over the pack's event stream.
        (Method::Post, "/query") => route_query(registry, max_body, req),
        // Roadmap §9.3's bench-button pane: the endpoint that feeds it.
        // Measures the pack's own reference parse over the pasted source
        // (the §10.1 rows the registry seam can measure honestly) and
        // reports the medians plus the losslessness gate.
        (Method::Post, "/bench") => route_bench(registry, max_body, req),
        // Roadmap §9.3's lexer-mode-stack pane: the endpoint that feeds
        // it. The pack's lex-mode facet runs its own lexgen mode lexer
        // (issue 022) over the pasted source and the response is the
        // deterministic `(mode, depth)` timeline the pane renders;
        // packs without a mode model refuse by name.
        (Method::Post, "/lex") => route_lex(registry, max_body, req),
        // Roadmap §9.3's parse-state trace overlay: the endpoint that
        // feeds it. The pack's registered shadow automaton (§7.4's
        // parse states) drives the table machine over the source's
        // token feed and the response is the deterministic positional
        // decision trace; packs without a registered automaton refuse
        // by name.
        (Method::Post, "/trace") => route_trace(registry, max_body, req),
        // Roadmap §9.3's "shareable permalinks": the state (pack +
        // source) encoded into the path itself — no storage, no query
        // strings. Mint (POST), restore (GET /permalink/<segment>), and
        // the shareable page (GET /p/<segment> — the same self-contained
        // page, which bootstraps from the path).
        (Method::Post, "/permalink") => route_permalink_mint(registry, max_body, req),
        (Method::Get, path) if path.starts_with("/permalink/") => {
            route_permalink_restore(registry, &path["/permalink/".len()..])
        }
        (Method::Get, path) if path.len() > "/p/".len() && path.starts_with("/p/") => Response {
            status: 200,
            content_type: HTML_CONTENT_TYPE,
            body: ui::PAGE.to_owned(),
        },
        // The restore and page routes are GET-only; a POST to either is
        // the method refusal (the same shape the exact-match routes
        // speak).
        (Method::Post, path) if path.starts_with("/p/") || path.starts_with("/permalink/") => {
            Response {
                status: 405,
                content_type: JSON_CONTENT_TYPE,
                body: "{\"error\":\"method not allowed\"}".to_owned(),
            }
        }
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

/// Timed runs per `/bench` median (the measurement's own metadata, on
/// the wire so the pane can say what it read). 64 medians a sub-100 ms
/// request even at the body cap: the medians stay stable on a quiet
/// host without the request outliving a browser's patience.
pub const BENCH_ITERS: u32 = 64;

/// The synthetic document root kind for the tree-build timing row —
/// the packs' event streams have no implicit root (`finish()` requires
/// exactly one), so the timed build wraps them in one node, numbered in
/// the packs' own implicit-root slot below the runtime-core sentinels
/// (collision-free; the kind value does not affect the build's cost).
const BENCH_SYNTHETIC_ROOT: u16 = u16::MAX - 3;

/// Route a `/bench` request: the same guards the other JSON routes
/// speak (413/400/404), then the measurement over the pack's own entry
/// points — one untimed parse for the document facts (recovery verdict,
/// token/node counts, the §3.3 losslessness gate), the median full-parse
/// cost per byte, and the median events→green tree-build cost per node
/// (the two §10.1 rows the pack-registry seam can measure honestly; the
/// budget *verdicts* stay with `syntact bench`, §9.1 row 4 — the pane
/// reports measurements, not pass/fail gates).
fn route_bench(registry: &Registry, max_body: usize, req: &Request) -> Response {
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
    // One untimed parse for the document facts and the losslessness
    // gate (§3.3: a bench on a non-lossless parse is a failure — the
    // gate rides every report, so the pane can mark it).
    let tree = (entry.parse)(&source);
    let Ok(root) = tree else {
        // The `Err` side is structural (recovery keeps content parses
        // lossless): a defect, named — never a silently wrong report.
        return named_refusal(
            500,
            "pack parse defect: the reference parse failed structurally",
        );
    };
    let input = runtime_core::input::Source::from_str_unchecked(&source);
    let lossless = root.render(&input) == source;
    let bytes = source.len();
    let tokens = root.token_ranges().len();
    let nodes = root.node_count();

    // Full-parse median: the tree is dropped each run; black_box keeps
    // the allocation observable (the CLI bench report's timing shape).
    let start_runs = |runs: &mut Vec<u128>| {
        for _ in 0..BENCH_ITERS {
            let start = std::time::Instant::now();
            if let Ok(tree) = (entry.parse)(&source) {
                std::hint::black_box(&tree);
            }
            runs.push(start.elapsed().as_nanos());
        }
    };
    let parse_ns_per_byte = {
        let mut runs = Vec::with_capacity(BENCH_ITERS as usize);
        start_runs(&mut runs);
        runs.sort_unstable();
        runs[runs.len() / 2] as f64 / (bytes.max(1) as f64)
    };

    // Tree-build median: precompute the stream outside the timed region
    // (the row measures the BUILD, not the pack's event construction),
    // then time `process → drive_sink → finish` per green node.
    let (events, token_ranges, _) = (entry.parse_events)(&source);
    let mut wrapped = Vec::with_capacity(events.len() + 2);
    wrapped.push(runtime_core::events::Event::Start {
        kind: BENCH_SYNTHETIC_ROOT,
        forward_parent: None,
    });
    wrapped.extend(events.iter().copied());
    wrapped.push(runtime_core::events::Event::Finish);
    let tree_ns_per_node = match runtime_core::events::process(&wrapped) {
        Ok(output) => {
            let ranges: Vec<std::ops::Range<u32>> = token_ranges
                .iter()
                .map(|(_, range)| range.clone())
                .collect();
            let mut runs = Vec::with_capacity(BENCH_ITERS as usize);
            for _ in 0..BENCH_ITERS {
                let start = std::time::Instant::now();
                let cache = std::sync::Arc::new(runtime_core::tree::NodeCache::new());
                let mut builder = runtime_core::tree::TreeBuilder::with_source(cache, &input);
                let built = runtime_core::sink::drive_sink(&output, &ranges, &mut builder)
                    .is_ok()
                    .then(|| builder.finish().ok());
                std::hint::black_box(built);
                runs.push(start.elapsed().as_nanos());
            }
            runs.sort_unstable();
            Some(runs[runs.len() / 2] as f64 / (nodes.max(1) as f64))
        }
        // The stream failed structural validation: the parse row stays
        // honest, the build row reports the defect (null — the pane
        // shows n/a) instead of a silently wrong number.
        Err(_) => None,
    };
    Response {
        status: 200,
        content_type: JSON_CONTENT_TYPE,
        body: wire::render_bench(&wire::BenchReport {
            pack: entry.name.to_owned(),
            ok: !root.has_error,
            bytes,
            tokens,
            nodes,
            iters: BENCH_ITERS,
            parse_ns_per_byte,
            tree_ns_per_node,
            lossless,
        }),
    }
}

/// Route a `/lex` request: the shared guards (413/400/404), then the
/// pack's lex-mode facet — the §9.3 "lexer mode stack" pane's data. A
/// pack without a mode model is a named refusal (the facet is opt-in;
/// an empty stack must never render as if it were data), mirroring the
/// query route's refusal discipline.
fn route_lex(registry: &Registry, max_body: usize, req: &Request) -> Response {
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
    let Some(facet) = entry.lex_modes else {
        return named_refusal(
            400,
            &format!(
                "pack \"{}\" carries no lex-mode facet — the lexer-mode-stack pane is opt-in per pack",
                entry.name
            ),
        );
    };
    let rows = (facet.spans)(&source);
    Response {
        status: 200,
        content_type: JSON_CONTENT_TYPE,
        body: wire::render_lex(&pack, facet.names, &rows),
    }
}

/// Route a `/trace` request: the shared guards (413/400/404), then the
/// pack's shadow-automaton facet — the §9.3 "parse-state trace overlay"
/// pane's data. A pack without a registered automaton is a named
/// refusal (nine of the ten packs today; the facet is opt-in), the
/// never-silently-skip discipline.
fn route_trace(registry: &Registry, max_body: usize, req: &Request) -> Response {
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
    let Some(facet) = entry.automaton else {
        return named_refusal(
            400,
            &format!(
                "pack \"{}\" carries no parse-state trace facet — the overlay is opt-in per pack",
                entry.name
            ),
        );
    };
    let (accepted, rows, rejection) = (facet.trace)(&source);
    Response {
        status: 200,
        content_type: JSON_CONTENT_TYPE,
        body: wire::render_trace(
            &pack,
            facet.token_names,
            accepted,
            &rows,
            rejection
                .as_ref()
                .map(|(offset, state, expected)| (*offset, *state, expected.as_slice())),
        ),
    }
}

/// Route a `/permalink` mint: the shared guards, then the pack check
/// (a link to a pack the service cannot parse is broken by
/// construction) and the deterministic encode.
fn route_permalink_mint(registry: &Registry, max_body: usize, req: &Request) -> Response {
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
    if registry.get(&pack).is_none() {
        let quoted = wire::json_str(&pack);
        return Response {
            status: 404,
            content_type: JSON_CONTENT_TYPE,
            body: format!(
                "{{\"error\":\"unknown pack: {}\"}}",
                &quoted[1..quoted.len() - 1]
            ),
        };
    }
    Response {
        status: 200,
        content_type: JSON_CONTENT_TYPE,
        body: wire::render_permalink(&wire::encode_permalink(&pack, &source)),
    }
}

/// Route a `/permalink/<segment>` restore: decode the state, name every
/// decode failure, and refuse a pack the registry does not carry — the
/// page bootstraps from these bytes, so a broken link reports why
/// instead of restoring into a silent empty document.
fn route_permalink_restore(registry: &Registry, segment: &str) -> Response {
    if segment.is_empty() {
        return Response {
            status: 404,
            content_type: JSON_CONTENT_TYPE,
            body: "{\"error\":\"not found\"}".to_owned(),
        };
    }
    let (pack, source) = match wire::decode_permalink(segment) {
        Ok(decoded) => decoded,
        // The refusal names the cause (invalid base64url, truncated
        // payload, unsupported version, pack length out of range, not
        // utf-8) — a broken link reports why, never a best-effort
        // decode.
        Err(error) => return named_refusal(400, &error.to_string()),
    };
    if registry.get(&pack).is_none() {
        let quoted = wire::json_str(&pack);
        return Response {
            status: 404,
            content_type: JSON_CONTENT_TYPE,
            body: format!(
                "{{\"error\":\"unknown pack: {}\"}}",
                &quoted[1..quoted.len() - 1]
            ),
        };
    }
    Response {
        status: 200,
        content_type: JSON_CONTENT_TYPE,
        body: wire::render_link_target(&pack, &source),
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
