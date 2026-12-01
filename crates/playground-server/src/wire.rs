//! Deterministic JSON serialization for the parse service (issue 038):
//! fixed field order, hand-rolled escaping, no map iteration — the same
//! request always serializes to the same bytes.

use std::ops::Range;
use std::sync::Arc;

use query::Match;
use runtime_core::tree::{GreenChild, GreenNode};

/// Quote a string as a JSON string literal with minimal escaping.
#[must_use]
pub fn json_str(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            ch if u32::from(ch) < 0x20 => {
                let _ =
                    std::fmt::Write::write_fmt(&mut out, format_args!("\\u{:04x}", u32::from(ch)));
            }
            ch => out.push(ch),
        }
    }
    out.push('"');
    out
}

/// Render a `/parse` response: pack, ok, the flat token list, and the
/// green tree. Fixed field order; `ok` is false when the tree carries
/// ERROR nodes (recovery kept it lossless — the request still succeeds).
#[must_use]
pub fn render_parse(pack: &str, tree: Result<Arc<GreenNode>, String>) -> String {
    let mut out = String::new();
    let _ = std::fmt::Write::write_fmt(
        &mut out,
        format_args!("{{\n  \"pack\": {},\n", json_str(pack)),
    );
    match tree {
        Ok(root) => {
            let _ = std::fmt::Write::write_fmt(
                &mut out,
                format_args!("  \"ok\": {},\n", !root.has_error),
            );
            let tokens = root.token_ranges();
            out.push_str("  \"tokens\": [\n");
            for (index, (kind, range)) in tokens.iter().enumerate() {
                let comma = if index + 1 < tokens.len() { "," } else { "" };
                let _ = std::fmt::Write::write_fmt(
                    &mut out,
                    format_args!(
                        "    {{\"kind\": {}, \"start\": {}, \"end\": {}}}{comma}\n",
                        kind, range.start, range.end
                    ),
                );
            }
            out.push_str("  ],\n  \"tree\": ");
            render_tree(&root, &mut out, 0, 0);
            out.push_str("\n}");
        }
        Err(message) => {
            let _ = std::fmt::Write::write_fmt(
                &mut out,
                format_args!("  \"ok\": false,\n  \"error\": {}\n", json_str(&message)),
            );
            out.push('}');
        }
    }
    out
}

/// Render a `/query` response: pack, the underlying parse's recovery
/// verdict, and the matches. Fixed field order; `ok` is false when the
/// underlying pack parse carried error events (recovery kept it
/// lossless — matching still runs, the verdict reports the tree).
/// Match spans and capture spans are byte offsets into the source;
/// capture names resolve through the compiled query's slot table.
#[must_use]
pub fn render_query(
    pack: &str,
    recovered: bool,
    matches: &[Match],
    capture_names: &[String],
) -> String {
    let mut out = String::new();
    let _ = std::fmt::Write::write_fmt(
        &mut out,
        format_args!(
            "{{\n  \"pack\": {},\n  \"ok\": {},\n",
            json_str(pack),
            !recovered
        ),
    );
    if matches.is_empty() {
        out.push_str("  \"matches\": []\n}");
        return out;
    }
    out.push_str("  \"matches\": [\n");
    for (index, matched) in matches.iter().enumerate() {
        let comma = if index + 1 < matches.len() { "," } else { "" };
        let _ = std::fmt::Write::write_fmt(
            &mut out,
            format_args!(
                "    {{\"pattern\": {}, \"start\": {}, \"end\": {}, \"captures\": [",
                matched.pattern, matched.span.start, matched.span.end,
            ),
        );
        if matched.captures.is_empty() {
            out.push(']');
        } else {
            out.push('\n');
            for (capture_index, capture) in matched.captures.iter().enumerate() {
                let capture_comma = if capture_index + 1 < matched.captures.len() {
                    ","
                } else {
                    ""
                };
                let name = capture_names
                    .get(usize::from(capture.slot))
                    .map_or("?", String::as_str);
                let _ = std::fmt::Write::write_fmt(
                    &mut out,
                    format_args!(
                        "      {{\"name\": {}, \"start\": {}, \"end\": {}}}{capture_comma}\n",
                        json_str(name),
                        capture.span.start,
                        capture.span.end,
                    ),
                );
            }
            out.push_str("    ]");
        }
        let _ = std::fmt::Write::write_fmt(&mut out, format_args!("}}{comma}\n"));
    }
    out.push_str("  ]\n}");
    out
}

/// One `/bench` measurement: the deterministic document facts plus the
/// two median timings the §10.1 budget table's registry-measurable rows
/// report (full parse per byte, events→green tree build per node).
/// The medians vary by host — the render fixes the *shape*, the caller
/// fixes the values.
#[derive(Debug, Clone, PartialEq)]
pub struct BenchReport {
    /// The pack that ran.
    pub pack: String,
    /// The underlying parse's recovery verdict (`false` when the tree
    /// carries ERROR nodes — recovery kept it lossless).
    pub ok: bool,
    /// Source length in bytes.
    pub bytes: usize,
    /// The pack's token count (the parsed tree's token leaves).
    pub tokens: usize,
    /// Green-node count of the parsed tree (the implicit root included).
    pub nodes: usize,
    /// Timed runs per median (the measurement's own metadata).
    pub iters: u32,
    /// Median full-parse cost per byte (ns/B).
    pub parse_ns_per_byte: f64,
    /// Median `process → drive_sink → finish` build cost per green node
    /// (ns/node, trivia excluded — the trivia records are a pack-private
    /// output, so the row is a lower bound by construction). `null` when
    /// the pack's event stream failed structural validation — the parse
    /// row stays honest, the build row reports the defect instead of a
    /// silently wrong number (the §10.1 row's scope note in the CLI's
    /// bench report, which this endpoint mirrors over the same seam).
    pub tree_ns_per_node: Option<f64>,
    /// `render(parse(x)) == x` — the §3.3 losslessness invariant (§10's
    /// bench discipline: a bench on a non-lossless parse is a failure).
    pub lossless: bool,
}

/// Render a `/bench` response: the measured report. Fixed field order,
/// three-decimal medians (display precision, not measurement precision);
/// a missing tree-build row renders `null` (the pane shows n/a) — the
/// numbers themselves vary by host, the shape never does.
#[must_use]
pub fn render_bench(report: &BenchReport) -> String {
    let tree = report
        .tree_ns_per_node
        .map_or_else(|| "null".to_owned(), |v| format!("{v:.3}"));
    let mut out = String::new();
    let _ = std::fmt::Write::write_fmt(
        &mut out,
        format_args!(
            "{{\n  \"pack\": {},\n  \"ok\": {},\n  \"bytes\": {},\n  \"tokens\": {},\n  \"nodes\": {},\n  \"iters\": {},\n  \"parse_ns_per_byte\": {:.3},\n  \"tree_ns_per_node\": {tree},\n  \"lossless\": {}\n}}",
            json_str(&report.pack),
            report.ok,
            report.bytes,
            report.tokens,
            report.nodes,
            report.iters,
            report.parse_ns_per_byte,
            report.lossless,
        ),
    );
    out
}

/// Render a `/lex` response: pack, the declared mode names, and the
/// mode-stack timeline (§9.3's "lexer mode stack" pane — each row is a
/// maximal byte run scanned in one `(mode, depth)` stack state; the
/// rows partition the source in scan order). Fixed field order — same
/// request → same bytes.
#[must_use]
pub fn render_lex(pack: &str, modes: &[&str], rows: &[(Range<u32>, u16, usize)]) -> String {
    let mut out = String::new();
    let _ = std::fmt::Write::write_fmt(
        &mut out,
        format_args!("{{\n  \"pack\": {},\n  \"modes\": [", json_str(pack)),
    );
    for (index, mode) in modes.iter().enumerate() {
        let comma = if index + 1 < modes.len() { ", " } else { "" };
        let _ = std::fmt::Write::write_fmt(&mut out, format_args!("{}{comma}", json_str(mode)));
    }
    out.push_str("],\n  \"spans\": [\n");
    for (index, (range, mode, depth)) in rows.iter().enumerate() {
        let comma = if index + 1 < rows.len() { "," } else { "" };
        let _ = std::fmt::Write::write_fmt(
            &mut out,
            format_args!(
                "    {{\"start\": {}, \"end\": {}, \"mode\": {mode}, \"depth\": {depth}}}{comma}\n",
                range.start, range.end
            ),
        );
    }
    out.push_str("  ]\n}");
    out
}

/// The pseudo-EOF sentinel's raw `Look` value (an expected-set entry
/// meaning end of input).
const EOF_LOOK: u32 = u32::MAX;

/// Render a `/trace` response: pack, the trace's token-name table, the
/// machine verdict, the positional decision rows, and the rejection
/// with its expected set named through the token table (§9.3's
/// "parse-state trace overlay" pane). Fixed field order — same request
/// → same bytes.
#[must_use]
pub fn render_trace(
    pack: &str,
    token_names: &[&str],
    accepted: bool,
    rows: &[(Range<u32>, u32, u16)],
    rejection: Option<(u32, u32, &[u32])>,
) -> String {
    let name_of = |look: u32| -> String {
        if look == EOF_LOOK {
            "end of input".to_owned()
        } else {
            token_names
                .get(usize::try_from(look).unwrap_or(usize::MAX))
                .copied()
                .unwrap_or("unrecognized")
                .to_owned()
        }
    };
    let mut out = String::new();
    let _ = std::fmt::Write::write_fmt(
        &mut out,
        format_args!("{{\n  \"pack\": {},\n  \"token_names\": [", json_str(pack)),
    );
    for (index, name) in token_names.iter().enumerate() {
        let comma = if index + 1 < token_names.len() {
            ", "
        } else {
            ""
        };
        let _ = std::fmt::Write::write_fmt(&mut out, format_args!("{}{comma}", json_str(name)));
    }
    let _ = std::fmt::Write::write_fmt(
        &mut out,
        format_args!("],\n  \"accepted\": {accepted},\n  \"steps\": [\n"),
    );
    for (index, (range, state, token)) in rows.iter().enumerate() {
        let comma = if index + 1 < rows.len() { "," } else { "" };
        let _ = std::fmt::Write::write_fmt(
            &mut out,
            format_args!(
                "    {{\"start\": {}, \"end\": {}, \"state\": {state}, \"token\": {token}}}{comma}\n",
                range.start, range.end
            ),
        );
    }
    out.push_str("  ],\n  \"rejection\": ");
    match rejection {
        None => out.push_str("null\n}"),
        Some((offset, state, expected)) => {
            let _ = std::fmt::Write::write_fmt(
                &mut out,
                format_args!("{{\"offset\": {offset}, \"state\": {state}, \"expected\": ["),
            );
            for (index, look) in expected.iter().enumerate() {
                let comma = if index + 1 < expected.len() { ", " } else { "" };
                let _ = std::fmt::Write::write_fmt(
                    &mut out,
                    format_args!("{}{comma}", json_str(&name_of(*look))),
                );
            }
            out.push_str("]}\n}");
        }
    }
    out
}

/// The permalink payload version (§9.3's "shareable permalinks"). A
/// bump means an incompatible payload shape: older links refuse with
/// `unsupported version` instead of decoding into garbage.
const PERMALINK_VERSION: u8 = 1;

/// The base64url alphabet (RFC 4648 §5, unpadded) — URL path-safe: no
/// `/`, no `?`, no `&`, no `=`.
const B64URL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/// A permalink segment that could not be restored. The named refusal's
/// message names the cause (the repo's never-silently-skip convention:
/// a broken link reports why, it never renders as an empty document).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PermalinkError(&'static str);

impl std::fmt::Display for PermalinkError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "malformed permalink: {}", self.0)
    }
}

impl std::error::Error for PermalinkError {}

/// Encode `(pack, source)` as a permalink path segment: the versioned
/// payload `[version][pack_len u16 LE][pack bytes][source bytes]`,
/// base64url unpadded. Deterministic (the same state always mints the
/// same link bytes) and stateless (the link IS the state — no storage,
/// no query strings; §9.3's "shareable permalinks" over a std-only
/// service). The pack name comes from the registry, whose names are
/// short static strings.
#[must_use]
pub fn encode_permalink(pack: &str, source: &str) -> String {
    let pack_len = u16::try_from(pack.len()).expect("registry pack names are short static strings");
    let mut payload = Vec::with_capacity(3 + pack.len() + source.len());
    payload.push(PERMALINK_VERSION);
    payload.extend_from_slice(&pack_len.to_le_bytes());
    payload.extend_from_slice(pack.as_bytes());
    payload.extend_from_slice(source.as_bytes());
    encode_b64url(&payload)
}

/// Decode a permalink segment back to `(pack, source)`.
///
/// # Errors
/// [`PermalinkError`] when the segment is not base64url, the payload is
/// truncated, the version is unknown, the pack length overruns the
/// payload, or the payload is not UTF-8.
pub fn decode_permalink(segment: &str) -> Result<(String, String), PermalinkError> {
    let payload = decode_b64url(segment)?;
    let version = *payload.first().ok_or(PermalinkError("truncated payload"))?;
    if version != PERMALINK_VERSION {
        return Err(PermalinkError("unsupported version"));
    }
    if payload.len() < 3 {
        return Err(PermalinkError("truncated payload"));
    }
    let pack_len = usize::from(u16::from_le_bytes([payload[1], payload[2]]));
    let rest = &payload[3..];
    if pack_len > rest.len() {
        return Err(PermalinkError("pack length out of range"));
    }
    let pack = std::str::from_utf8(&rest[..pack_len])
        .map_err(|_| PermalinkError("payload is not utf-8"))?;
    let source = std::str::from_utf8(&rest[pack_len..])
        .map_err(|_| PermalinkError("payload is not utf-8"))?;
    Ok((pack.to_owned(), source.to_owned()))
}

/// Encode bytes as unpadded base64url.
fn encode_b64url(payload: &[u8]) -> String {
    let mut out = String::with_capacity(payload.len().div_ceil(3) * 4);
    let mut acc = 0u32;
    let mut bits = 0u32;
    for &byte in payload {
        acc = (acc << 8) | u32::from(byte);
        bits += 8;
        while bits >= 6 {
            bits -= 6;
            let index = ((acc >> bits) & 0x3F) as usize;
            out.push(B64URL[index] as char);
        }
    }
    if bits > 0 {
        let index = ((acc << (6 - bits)) & 0x3F) as usize;
        out.push(B64URL[index] as char);
    }
    out
}

/// Decode unpadded base64url; any char outside the alphabet refuses
/// (canonical links only — a corrupted link is a named refusal, never
/// a best-effort decode).
fn decode_b64url(segment: &str) -> Result<Vec<u8>, PermalinkError> {
    let mut out = Vec::with_capacity(segment.len() * 3 / 4 + 3);
    let mut acc = 0u32;
    let mut bits = 0u32;
    for ch in segment.bytes() {
        let value = match ch {
            b'A'..=b'Z' => u32::from(ch - b'A'),
            b'a'..=b'z' => u32::from(ch - b'a') + 26,
            b'0'..=b'9' => u32::from(ch - b'0') + 52,
            b'-' => 62,
            b'_' => 63,
            _ => return Err(PermalinkError("invalid base64url")),
        };
        acc = (acc << 6) | value;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((acc >> bits) & 0xFF) as u8);
        }
    }
    Ok(out)
}

/// Render a minted permalink: the shareable path (the browser installs
/// it with `history.pushState` — the link is the whole state).
#[must_use]
pub fn render_permalink(segment: &str) -> String {
    format!("{{\n  \"permalink\": \"/p/{segment}\"\n}}")
}

/// Render a restored permalink target: the state the page bootstraps
/// from (the same JSON shape the `/parse` request carries).
#[must_use]
pub fn render_link_target(pack: &str, source: &str) -> String {
    format!(
        "{{\n  \"pack\": {},\n  \"source\": {}\n}}",
        json_str(pack),
        json_str(source)
    )
}

/// Render one green subtree at `level` of pretty-printing, anchored at
/// `start` (the node's absolute offset — leaves carry no position, so
/// token ranges derive from the running cursor). Children get a 4-space
/// column plus two per level; closers get two per level plus two
/// (aligned under the inline `{"node": ...}` wrapper).
fn render_tree(node: &GreenNode, out: &mut String, level: usize, start: u32) {
    let _ = std::fmt::Write::write_fmt(
        out,
        format_args!(
            "{{\"node\": {{\"kind\": {}, \"error\": {}, \"children\": ",
            node.kind, node.has_error
        ),
    );
    if node.children.is_empty() {
        out.push_str("[]");
    } else {
        let pad = format!("{:1$}", "", 4 + 2 * level);
        let close = format!("{:1$}", "", 2 + 2 * level);
        out.push_str("[\n");
        let mut cursor = start;
        for (index, child) in node.children.iter().enumerate() {
            let comma = if index + 1 < node.children.len() {
                ","
            } else {
                ""
            };
            let end = cursor.saturating_add(child.text_len());
            match child {
                GreenChild::Node(inner) => {
                    out.push_str(&pad);
                    render_tree(inner, out, level + 1, cursor);
                    out.push_str(comma);
                    out.push('\n');
                }
                GreenChild::Token { kind, .. } => {
                    let _ = std::fmt::Write::write_fmt(
                        out,
                        format_args!(
                            "{pad}{{\"token\": {{\"kind\": {kind}, \"range\": [{cursor}, {end}]}}}}{comma}\n"
                        ),
                    );
                }
            }
            cursor = end;
        }
        out.push_str(&close);
        out.push(']');
    }
    out.push_str("}}");
}

/// The request body is not a JSON object carrying `pack` and `source`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExtractError;

impl std::fmt::Display for ExtractError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("request body is not a JSON object with `pack` and `source` strings")
    }
}

impl std::error::Error for ExtractError {}

/// Extract `(pack, source)` from a `/parse` request body: a tiny
/// JSON-object scanner that accepts `{"pack": "...", "source": "..."}`
/// (any key order, unknown keys ignored, minimal string unescaping).
///
/// # Errors
/// When the body is not a JSON object with string values for both keys.
pub fn extract_pack_source(body: &str) -> Result<(String, String), ExtractError> {
    let [pack, source] = scan_string_fields(body, &["pack", "source"])?;
    Ok((pack, source))
}

/// Extract `(pack, source, query)` from a `/query` request body — the
/// same scanner, one field more (`query` is the query *text*, not a
/// file path).
///
/// # Errors
/// When the body is not a JSON object with string values for all three
/// keys.
pub fn extract_pack_source_query(body: &str) -> Result<(String, String, String), ExtractError> {
    let [pack, source, query] = scan_string_fields(body, &["pack", "source", "query"])?;
    Ok((pack, source, query))
}

/// The shared JSON-object scanner: reads string values for `keys` (any
/// key order, unknown keys skipped, duplicate keys keep the first).
fn scan_string_fields<const N: usize>(
    body: &str,
    keys: &[&str; N],
) -> Result<[String; N], ExtractError> {
    let bytes = body.as_bytes();
    let mut i = 0usize;
    skip_ws(bytes, &mut i);
    if bytes.get(i) != Some(&b'{') {
        return Err(ExtractError);
    }
    i += 1;
    let mut found: [Option<String>; N] = std::array::from_fn(|_| None);
    loop {
        skip_ws(bytes, &mut i);
        match bytes.get(i) {
            Some(b'}') => break,
            Some(b',') => {
                i += 1;
                continue;
            }
            Some(b'"') => {}
            _ => return Err(ExtractError),
        }
        let key = scan_string(body, &mut i)?;
        skip_ws(bytes, &mut i);
        if bytes.get(i) != Some(&b':') {
            return Err(ExtractError);
        }
        i += 1;
        skip_ws(bytes, &mut i);
        if let Some(slot) = keys
            .iter()
            .position(|candidate| *candidate == key)
            .filter(|position| found[*position].is_none())
        {
            found[slot] = Some(scan_string(body, &mut i)?);
        } else {
            skip_value(body, &mut i)?;
        }
    }
    let mut out: [String; N] = std::array::from_fn(|_| String::new());
    for (index, slot) in found.into_iter().enumerate() {
        out[index] = slot.ok_or(ExtractError)?;
    }
    Ok(out)
}

fn skip_ws(bytes: &[u8], i: &mut usize) {
    while *i < bytes.len() && matches!(bytes[*i], b' ' | b'\t' | b'\n' | b'\r') {
        *i += 1;
    }
}

/// Scan a JSON string starting at `bytes[*i] == '"'`, returning the
/// unescaped contents and advancing past the closing quote.
fn scan_string(body: &str, i: &mut usize) -> Result<String, ExtractError> {
    let bytes = body.as_bytes();
    if bytes.get(*i) != Some(&b'"') {
        return Err(ExtractError);
    }
    *i += 1;
    let mut out = String::new();
    while *i < bytes.len() {
        match bytes[*i] {
            b'"' => {
                *i += 1;
                return Ok(out);
            }
            b'\\' => {
                let next = bytes.get(*i + 1).ok_or(ExtractError)?;
                *i += 2;
                match next {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'n' => out.push('\n'),
                    b't' => out.push('\t'),
                    b'r' => out.push('\r'),
                    b'b' => out.push('\u{8}'),
                    b'f' => out.push('\u{c}'),
                    b'u' => {
                        let hex = body.get(*i..*i + 4).ok_or(ExtractError)?;
                        let code = u32::from_str_radix(hex, 16).map_err(|_| ExtractError)?;
                        let ch = char::from_u32(code).ok_or(ExtractError)?;
                        *i += 4;
                        out.push(ch);
                    }
                    _ => return Err(ExtractError),
                }
            }
            _ => {
                let ch = body[*i..].chars().next().ok_or(ExtractError)?;
                *i += ch.len_utf8();
                out.push(ch);
            }
        }
    }
    Err(ExtractError)
}

/// Skip a non-string JSON value (number, bool, null, or nested
/// structure) — the playground only needs the two string fields.
fn skip_value(body: &str, i: &mut usize) -> Result<(), ExtractError> {
    let bytes = body.as_bytes();
    match bytes.get(*i) {
        Some(b'"') => {
            scan_string(body, i)?;
            Ok(())
        }
        Some(b'{' | b'[') => {
            let open = bytes[*i];
            let close = if open == b'{' { b'}' } else { b']' };
            let mut depth = 0usize;
            let mut in_str = false;
            while *i < bytes.len() {
                let b = bytes[*i];
                if in_str {
                    if b == b'\\' {
                        *i += 2;
                        continue;
                    }
                    if b == b'"' {
                        in_str = false;
                    }
                } else {
                    match b {
                        b'"' => in_str = true,
                        b if b == open => depth += 1,
                        b if b == close => {
                            depth -= 1;
                            if depth == 0 {
                                *i += 1;
                                return Ok(());
                            }
                        }
                        _ => {}
                    }
                }
                *i += 1;
            }
            Err(ExtractError)
        }
        Some(_) => {
            while *i < bytes.len()
                && !matches!(bytes[*i], b',' | b'}' | b']' | b' ' | b'\n' | b'\t' | b'\r')
            {
                *i += 1;
            }
            Ok(())
        }
        None => Err(ExtractError),
    }
}
