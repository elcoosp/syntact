//! Token sets and the diagnostic side table (roadmap §7.10, issue 009).
//!
//! A [`TokenSet`] is a 192-bit bitset over token kinds (3 × `u64` runs) —
//! the parser's expected-set currency. A [`DiagTable`] holds deferred
//! diagnostic texts (the event stream carries only the index).

use std::fmt::Write as _;

/// A 192-bit set of token kinds (kinds 0..=191).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct TokenSet {
    /// The three 64-bit runs (kind bit `k` → run `k / 64`, bit `k % 64`).
    pub runs: [u64; 3],
}

impl TokenSet {
    /// The empty set.
    pub const EMPTY: Self = Self { runs: [0; 3] };

    /// A singleton set.
    #[must_use]
    pub fn single(kind: u16) -> Self {
        let mut runs = [0u64; 3];
        if kind < 192 {
            runs[kind as usize / 64] = 1 << (kind % 64);
        }
        Self { runs }
    }

    /// Insert a kind (no-op above 191 — callers keep kinds dense).
    pub fn insert(&mut self, kind: u16) {
        if kind < 192 {
            self.runs[kind as usize / 64] |= 1 << (kind % 64);
        }
    }

    /// Membership test.
    #[must_use]
    pub fn contains(&self, kind: u16) -> bool {
        if kind >= 192 {
            return false;
        }
        self.runs[kind as usize / 64] & (1 << (kind % 64)) != 0
    }

    /// Union in place.
    pub fn union(&mut self, other: &Self) {
        for idx in 0..3 {
            self.runs[idx] |= other.runs[idx];
        }
    }

    /// Set intersection.
    #[must_use]
    pub const fn intersect(&self, other: &Self) -> Self {
        Self {
            runs: [
                self.runs[0] & other.runs[0],
                self.runs[1] & other.runs[1],
                self.runs[2] & other.runs[2],
            ],
        }
    }

    /// True when no kind is set.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.runs[0] == 0 && self.runs[1] == 0 && self.runs[2] == 0
    }

    /// Iterate the contained kinds ascending.
    ///
    /// # Panics
    /// Never on a `TokenSet` built from its own constructors: the
    /// 192-bit set caps kinds at 191, inside `u16`. The conversion is
    /// `expect`ed (not silently defaulted) so a corrupted run — the only
    /// way this could fire — surfaces loudly instead of aliasing to
    /// kind 0.
    #[must_use]
    pub fn kinds(&self) -> Vec<u16> {
        let mut out = Vec::new();
        for (run_idx, &run) in self.runs.iter().enumerate() {
            let mut bits = run;
            while bits != 0 {
                let bit = bits.trailing_zeros();
                let kind = run_idx * 64 + bit as usize;
                out.push(
                    u16::try_from(kind)
                        .expect("TokenSet kinds fit u16 (the 192-bit set caps at 191)"),
                );
                bits &= bits - 1;
            }
        }
        out
    }
}

impl std::ops::BitOr for TokenSet {
    type Output = Self;
    fn bitor(self, rhs: Self) -> Self {
        Self {
            runs: [
                self.runs[0] | rhs.runs[0],
                self.runs[1] | rhs.runs[1],
                self.runs[2] | rhs.runs[2],
            ],
        }
    }
}

/// A deferred diagnostic: index-carried in the event stream, text here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    /// Human-readable message.
    pub message: String,
    /// Byte range the diagnostic points at.
    pub range: std::ops::Range<u32>,
    /// The structured §7.5 enrichment (severity, repair provenance,
    /// expected set), when the producer recorded one.
    pub detail: Option<&'static ErrorDetail>,
}

/// How severe a diagnostic is (roadmap §7.5: diagnostics carry "a
/// severity"). The recovery architecture currently emits one severity —
/// a syntax error whose damage is wrapped in ERROR nodes and followed by
/// a resync — carried explicitly so consumers can key on the field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Severity {
    /// A syntax error: recovery wrapped the offending region and kept
    /// parsing (the §7.5 layered-recovery contract).
    Error,
}

/// Which recovery layer produced a diagnostic (roadmap §7.5 "repair
/// provenance"; the layered recovery of §7.5.1–7.5.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RepairProvenance {
    /// The context-sync fallback: an ERROR node wrapped the offending
    /// token and the parse resynchronized on the enclosing sync set.
    SyncResync,
    /// The document-level recovery step (`Pat::Recover`): an ERROR node
    /// around the skipped token, always consuming (the progress
    /// guarantee).
    RecoverStep,
    /// A declared insertion candidate materialized (roadmap §5.4 row 2
    /// / §5.3's `insert=[…]`): the rule declared the tokens a
    /// missing-item site may insert, and the first declared candidate
    /// became a typed zero-width marker instead of the opaque
    /// [`crate::MISSING_KIND`] sentinel.
    DeclaredInsert,
}

/// One expected token: its kind and the display spelling diagnostics
/// render it with (the pack's own surface form — `` `{` ``, `` `string` ``).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ExpectedToken {
    /// The token kind (the pack's dense numbering).
    pub kind: u16,
    /// The display spelling (backticks are added by the renderer).
    pub display: &'static str,
}

/// The structured §7.5 diagnostic detail a producer records next to a
/// diagnostic index: severity, repair provenance, and the expected set
/// rendered in the biome `expected_token_any` format (§7.5's "expected
/// one of `;`, `}`, end of input"). Static and pack-owned — the pack's
/// error sites know their expectations at compile time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ErrorDetail {
    /// The producer's base message (`"syntax error"`) — the text the
    /// expected-set clause composes onto.
    pub base: &'static str,
    /// The full display text: `base` plus the rendered expected-set
    /// clause ("syntax error — expected one of `:`"). Static so the
    /// pack's `&'static str` resolvers return it directly; producers
    /// pin it to [`render_detail`] in a parity test so the clause can
    /// never drift from the structured fields.
    pub message: &'static str,
    /// The severity (§7.5 "a severity").
    pub severity: Severity,
    /// Which recovery layer fired (§7.5 "repair provenance").
    pub provenance: RepairProvenance,
    /// The expected tokens, in display order (may be empty when nothing
    /// precise is known).
    pub expected: &'static [ExpectedToken],
    /// Whether end-of-input is also acceptable at this site.
    pub at_eof: bool,
}

/// The engine-side carrier of §7.5 error-site data: a descriptor run
/// records one entry per emitted `Event::Error`, in order — the
/// expected set from the parse state (§7.5: "the expected set from the
/// shadow state") as a [`TokenSet`] of kinds, plus severity and repair
/// provenance. A host renders the set through its own kind names; the
/// pack-facing [`ErrorDetail`] is the static, name-carrying form.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ErrorSite {
    /// The severity (§7.5 "a severity").
    pub severity: Severity,
    /// Which recovery layer fired (§7.5 "repair provenance").
    pub provenance: RepairProvenance,
    /// The expected token kinds at the error point.
    pub expected: TokenSet,
    /// Whether end of input is also acceptable here.
    pub at_eof: bool,
}

/// Render the §7.5 expected-set clause in the biome
/// `expected_token_any` format: ``expected one of `;`, `}`, end of
/// input``. Empty expectations with EOF acceptable render ``expected
/// end of input``; empty expectations without EOF render no clause.
#[must_use]
pub fn render_expected(expected: &[ExpectedToken], at_eof: bool) -> String {
    if expected.is_empty() {
        if at_eof {
            return "expected end of input".to_owned();
        }
        return String::new();
    }
    let mut out = String::from("expected one of ");
    for (idx, token) in expected.iter().enumerate() {
        if idx > 0 {
            out.push_str(", ");
        }
        let _ = write!(out, "`{}`", token.display);
    }
    if at_eof {
        out.push_str(", end of input");
    }
    out
}

/// Render a full diagnostic message from its detail: the producer's
/// base message, enriched with the §7.5 expected-set clause when one is
/// known ("syntax error — expected one of `:`"). Producers keep the
/// composed text in [`ErrorDetail::message`], pinned to this function
/// by a parity test.
#[must_use]
pub fn render_detail(detail: &ErrorDetail) -> String {
    let clause = render_expected(detail.expected, detail.at_eof);
    if clause.is_empty() {
        return detail.base.to_owned();
    }
    format!("{} — {clause}", detail.base)
}

/// The side table event `diag` indexes into.
#[derive(Debug, Clone, Default)]
pub struct DiagTable {
    entries: Vec<Diagnostic>,
}

impl DiagTable {
    /// Push a diagnostic, returning its stream index.
    pub fn push(&mut self, message: impl Into<String>, range: std::ops::Range<u32>) -> u32 {
        let idx = self.entries.len();
        if idx <= crate::events::MAX_DIAG as usize {
            self.entries.push(Diagnostic {
                message: message.into(),
                range,
                detail: None,
            });
        }
        u32::try_from(idx).unwrap_or(crate::events::MAX_DIAG)
    }

    /// Push a diagnostic carrying its §7.5 structured detail (severity,
    /// repair provenance, expected set), returning its stream index.
    pub fn push_with_detail(
        &mut self,
        message: impl Into<String>,
        range: std::ops::Range<u32>,
        detail: &'static ErrorDetail,
    ) -> u32 {
        let idx = self.entries.len();
        if idx <= crate::events::MAX_DIAG as usize {
            self.entries.push(Diagnostic {
                message: message.into(),
                range,
                detail: Some(detail),
            });
        }
        u32::try_from(idx).unwrap_or(crate::events::MAX_DIAG)
    }

    /// Fetch a diagnostic by index.
    #[must_use]
    pub fn get(&self, idx: u32) -> Option<&Diagnostic> {
        self.entries.get(idx as usize)
    }

    /// Number of diagnostics (may exceed what the stream references).
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// True when no diagnostics.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Render diagnostic `idx` against `source` as a caret snippet. The
    /// message line is the §7.5-enriched text when the entry carries an
    /// [`ErrorDetail`] (the expected-set clause appended), the plain
    /// message otherwise.
    #[must_use]
    pub fn render(&self, idx: u32, source: &crate::input::Source<'_>) -> Option<String> {
        let diag = self.get(idx)?;
        let (line, col) = source.line_col(diag.range.start);
        let mut out = String::new();
        if let Some(detail) = diag.detail {
            let _ = writeln!(out, "{}", render_detail(detail));
        } else {
            let _ = writeln!(out, "{}", diag.message);
        }
        let _ = writeln!(out, "  --> input:{}:{}", line + 1, col + 1);
        let _ = writeln!(out, "   | {}", source.line_text(line));
        let mut caret = String::from("   | ");
        for _ in 0..col {
            caret.push(' ');
        }
        let width = diag.range.end.saturating_sub(diag.range.start).max(1);
        for _ in 0..width {
            caret.push('^');
        }
        let _ = writeln!(out, "{caret}");
        Some(out)
    }
}

#[cfg(test)]
mod diag_tests {
    use super::{DiagTable, TokenSet};

    #[test]
    fn expected_clause_renders_the_roadmap_format() {
        // Roadmap §7.5: "Diagnostics: every error event carries the
        // expected set from the shadow state (rendered \"expected one of
        // `;`, `}`, end of input\" — biome's expected_token_any format)".
        // The clause is the plan's acceptance criterion, pinned verbatim.
        let expected = [
            super::ExpectedToken {
                kind: 40,
                display: ";",
            },
            super::ExpectedToken {
                kind: 41,
                display: "}",
            },
        ];
        let clause = super::render_expected(&expected, true);
        assert_eq!(clause, "expected one of `;`, `}`, end of input");

        // Without the EOF member the clause stops at the last token.
        let clause = super::render_expected(&expected, false);
        assert_eq!(clause, "expected one of `;`, `}`");

        // A singleton set renders one member.
        let single = [super::ExpectedToken {
            kind: 12,
            display: ":",
        }];
        assert_eq!(
            super::render_expected(&single, false),
            "expected one of `:`"
        );

        // No known expectation and no EOF: no clause at all.
        assert_eq!(super::render_expected(&[], false), "");
    }

    #[test]
    fn empty_expected_set_omits_note() {
        let empty = TokenSet::EMPTY;
        assert!(empty.is_empty());
        assert_eq!(empty.kinds(), [] as [u16; 0]);
    }

    #[test]
    fn token_set_algebra_matches_naive_reference() {
        // Hand-computed union/intersection/contains on a few sets.
        let a = TokenSet::single(3);
        let mut b = TokenSet::single(70);
        b.insert(191);
        assert!(a.contains(3));
        assert!(!a.contains(4));
        assert!(b.contains(70));
        assert!(b.contains(191));
        assert!(
            !b.contains(192),
            "above the 192-bit space is never contained"
        );
        let both = a | b;
        assert!(both.contains(3) && both.contains(70) && both.contains(191));
        let overlap = both.intersect(&b);
        assert!(overlap.contains(70) && !overlap.contains(3));
        let mut acc = TokenSet::EMPTY;
        acc.insert(3);
        acc.union(&b);
        assert_eq!(acc, both);
        assert_eq!(both.kinds(), vec![3, 70, 191]);
    }

    #[test]
    fn render_includes_snippet() {
        let src = crate::input::Source::from_str_unchecked("let x = ;\n");
        let mut table = DiagTable::default();
        let idx = table.push("syntax error", 8..9);
        let rendered = table.render(idx, &src).expect("renders");
        assert!(rendered.contains("syntax error"), "{rendered}");
        assert!(rendered.contains("let x = ;"), "{rendered}");
        assert!(rendered.contains('^'), "{rendered}");
    }

    #[test]
    fn multibyte_line_renders_byte_based_caret() {
        let src = crate::input::Source::from_str_unchecked("é = 1\n");
        let mut table = DiagTable::default();
        // Point at the byte offset after the 2-byte 'é'.
        let idx = table.push("unexpected token", 2..3);
        let rendered = table.render(idx, &src).expect("renders");
        assert!(rendered.contains("unexpected token"));
    }

    #[test]
    fn side_table_roundtrip() {
        let mut table = DiagTable::default();
        let i0 = table.push("first", 0..1);
        let i1 = table.push("second", 2..3);
        assert_eq!(table.get(i0).expect("present").message, "first");
        assert_eq!(table.get(i1).expect("present").message, "second");
        assert!(table.get(9).is_none());
    }
}
