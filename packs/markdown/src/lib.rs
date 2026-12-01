//! # packs-markdown — community Markdown pack (issue 040)
//!
//! Reference Markdown-subset parser on the runtime-core event protocol,
//! at the flagship TDD bar: ATX headings (`#`–`######`), paragraph
//! lines, blank-line separation. Emphasis, lists, and fences are outside
//! the v0 subset — their bytes ride text tokens losslessly.
//!
//! Kind numbering (mirroring the other packs):
//! - node kinds: [`kinds`], tokens: [`token_kinds`] (dense continuation),
//! - offending regions: [`runtime_core::ERROR_KIND`] nodes and tokens,
//! - implicit root: [`ROOT_KIND`].
//!
//! # Trivia discipline (ADR-008)
//!
//! Leading whitespace of a line and blank lines are whitespace trivia;
//! the newline that terminates a line is a **structural token** (it
//! ends paragraphs, like CSV rows). Tokens + trivia partition
//! `[0, len)` so `render(parse(x)) == x` byte-for-byte.

pub mod reference;

/// Node kinds for the Markdown-subset grammar (dense).
pub mod kinds {
    /// An ATX heading: `# text`.
    pub const HEADING: u16 = 0;
    /// One paragraph line of plain text.
    pub const PARAGRAPH: u16 = 1;

    /// The grammar's node-kind names in query spelling (lowercase
    /// kebab), in id order — the canonical name↔id table the
    /// registry's kind-name facet serves (§7.8's kind validation,
    /// §9.3's query matcher; the `kinds` module's node space, the
    /// established resolver name space — ids strictly ascending).
    pub const KIND_NAMES: &[(&str, u16)] = &[("heading", HEADING), ("paragraph", PARAGRAPH)];
}

/// Token kinds — dense continuation of [`kinds`].
pub mod token_kinds {
    /// `#`…`######` (1–6 hashes followed by a space or line end).
    pub const ATX: u16 = 2;
    /// The text run to the line end (may be empty after a bare `#`).
    pub const TEXT: u16 = 3;
    /// `\n` — the line terminator (structural).
    pub const NEWLINE: u16 = 4;
    /// Leading spaces/tabs and blank lines: never a token event.
    pub const WHITESPACE: u16 = 5;
}

/// Implicit document-root kind for the green tree — pack-local sentinel,
/// numbered below the runtime-core sentinels so the pack's dense
/// `0..=5` ids stay collision-free.
pub const ROOT_KIND: u16 = u16::MAX - 5;

/// Parse Markdown source into a green tree (the full integration:
/// `parse_events` → `process` → `drive_sink` → `TreeBuilder`).
///
/// # Errors
/// Structural errors (a malformed event stream) propagate as `Err`;
/// malformed *Markdown* is recovered, not an error.
pub fn parse(source: &str) -> Result<std::sync::Arc<runtime_core::tree::GreenNode>, String> {
    reference::parse(source)
}

/// A fenced code region detected in Markdown source — the host side of
/// the §16.C.2 per-region grammar switch ("markdown+code fences").
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodeFence {
    /// The opening line's info string (trimmed; empty for a bare fence).
    pub info: String,
    /// The bytes between the opening fence line's newline and the
    /// closing fence line's start (to EOF when unterminated).
    pub body: std::ops::Range<u32>,
    /// The whole fence: opening line start .. closing line end, both
    /// fence lines included (their trailing newline excluded).
    pub whole: std::ops::Range<u32>,
}

/// Detect the fenced code regions in `source` (§16.C.2's host side).
///
/// The v0 subset keeps fence bytes in the tree as text tokens
/// (lossless); this pure detector is what `pack_registry`'s
/// per-region grammar switch consumes — the tree itself stays
/// untouched. A fence opens at a line starting with ```` ``` ```` and
/// closes at the next such line (an unterminated fence runs to EOF, the
/// `CommonMark` behavior); the info string is the rest of the opening
/// line, trimmed. Bare fences (empty info) are still reported —
/// switching to a pack is the registry's decision, not the detector's.
#[must_use]
pub fn code_fences(source: &str) -> Vec<CodeFence> {
    let len = u32::try_from(source.len()).unwrap_or(u32::MAX);
    let mut fences = Vec::new();
    let mut pos = 0_u32;
    while pos < len {
        // The opening line's `ends_with_newline` half is unused here
        // (the fence body starts at the line end either way); the
        // closing line's half is the `whole` range's boundary below.
        let Some((line_start, line_end, _)) = line_bounds(source, pos) else {
            break;
        };
        let line = &source[line_start as usize..line_end as usize];
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if let Some(info_str) = trimmed.strip_prefix("```") {
            let info = info_str.trim().to_string();
            // Scan for the closing fence: the next line starting with
            // ``` (three or more backticks, the detector's v0 rule).
            let mut scan = line_end;
            let mut body_end = len;
            let mut whole_end = len;
            let mut resume = len;
            while scan < len {
                let Some((start2, end2, has_newline2)) = line_bounds(source, scan) else {
                    break;
                };
                if source[start2 as usize..end2 as usize]
                    .trim_end_matches(['\r', '\n'])
                    .starts_with("```")
                {
                    body_end = start2;
                    whole_end = if has_newline2 { end2 - 1 } else { end2 };
                    resume = end2;
                    break;
                }
                scan = end2;
            }
            fences.push(CodeFence {
                info,
                body: line_end..body_end,
                whole: line_start..whole_end,
            });
            pos = resume;
            continue;
        }
        pos = line_end;
    }
    fences
}

/// The bounds of the line starting at `pos`: `(start, end_after_newline,
/// ends_with_newline)`. `None` past the end.
fn line_bounds(source: &str, pos: u32) -> Option<(u32, u32, bool)> {
    let start = usize::try_from(pos).expect("pos fits usize");
    if start >= source.len() {
        return None;
    }
    let rest = &source[start..];
    match rest.find('\n') {
        Some(nl) => Some((
            pos,
            pos + u32::try_from(nl).expect("line fits u32") + 1,
            true,
        )),
        None => Some((pos, len32(source), false)),
    }
}

fn len32(source: &str) -> u32 {
    u32::try_from(source.len()).unwrap_or(u32::MAX)
}

/// The pack's [`Language`](runtime_core::language::Language) identity
/// (roadmap §8's "traits (runtime-core)" sketch block): the trait face of
/// this pack — the same lossless parse behind the typed seam, tagged with
/// the runtime ABI it was built against.
pub struct Markdown;

impl runtime_core::language::Language for Markdown {
    const NAME: &'static str = "markdown";
    const ABI: runtime_core::language::AbiTag = runtime_core::language::AbiTag::RUNTIME;
    type Green = std::sync::Arc<runtime_core::tree::GreenNode>;

    fn parse(source: &str) -> Result<Self::Green, runtime_core::query::ParseFailure> {
        crate::parse(source).map_err(runtime_core::query::ParseFailure::from)
    }
}

/// §9.5's compile-time check ("pin `runtime-core` by semver + `AbiTag`
/// (compile-time check)"): a pack tagged with a foreign ABI tag refuses
/// to compile.
const _: () = <Markdown as runtime_core::language::Pinned>::PIN;

#[cfg(test)]
mod tests;
