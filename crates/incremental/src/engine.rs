//! The reuse engine (issue 030): damage classification, the margin
//! window fast path with safety predicates, splicing, and the reuse
//! statistics the tests gate on.

use std::ops::Range;

use crate::diff::{changed_ranges, fnv1a};
use crate::edit::Edit;

/// A token stream source: `(kind, byte range)` pairs tiling the input.
pub trait Lexer {
    /// Lex `source` fully (clean or recovered — error regions ride
    /// their own tokens, exactly like the packs' side tables).
    fn lex(&self, source: &str) -> Vec<(u16, Range<u32>)>;
}

/// A lexer backed by any whole-document parse: the ranges side table IS
/// the token stream (this is how the packs plug in).
pub struct ParseLexer<F: Fn(&str) -> Vec<(u16, Range<u32>)>> {
    /// The pack's `parse_events`-style range extractor.
    pub parse: F,
}

impl<F: Fn(&str) -> Vec<(u16, Range<u32>)>> Lexer for ParseLexer<F> {
    fn lex(&self, source: &str) -> Vec<(u16, Range<u32>)> {
        (self.parse)(source)
    }
}

/// Hash of a token's lexical context: `(prev kind, prev text, own kind,
/// own text, next kind, next text)` — two tokens with equal context
/// hashes are interchangeable for reuse purposes.
///
/// The type is also the §16.C.2 region-switch seam: [`ContextHash::region`]
/// derives the key a fenced region's token stream was produced under
/// (the pack the per-region grammar switch resolved), so the reuse
/// engine can refuse reuse across a kind-space switch (§7.7's predicate
/// list, "context hash matches (lezer)"; §2.8's strict-mode refusal).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContextHash(pub u64);

impl ContextHash {
    /// Hash the flanks around token `index` in `tokens` over `source`.
    #[must_use]
    pub fn around(tokens: &[(u16, Range<u32>)], source: &str, index: usize) -> Option<Self> {
        let (kind, range) = tokens.get(index)?;
        let text = |r: &Range<u32>| {
            let start = (r.start as usize).min(source.len());
            let end = (r.end as usize).min(source.len()).max(start);
            &source[start..end]
        };
        let prev = index
            .checked_sub(1)
            .and_then(|p| tokens.get(p))
            .map_or(0, |(k, r)| {
                fnv1a_kind(*k, 0).wrapping_add(fnv1a(text(r).as_bytes()))
            });
        let next = tokens.get(index + 1).map_or(0, |(k, r)| {
            fnv1a_kind(*k, 1).wrapping_add(fnv1a(text(r).as_bytes()))
        });
        Some(Self(
            fnv1a_kind(*kind, 2)
                .wrapping_add(fnv1a(text(range).as_bytes()))
                .wrapping_mul(3)
                .wrapping_add(prev)
                .wrapping_add(next),
        ))
    }

    /// The §16.C.2 region-switch key: the digest of the pack a fenced
    /// region's grammar switch resolved to — the kind space the
    /// region's token stream was produced under. Two regions whose
    /// switch resolved to the same pack share the key (reuse keyed on
    /// the kind space, nothing else — info-string variants that resolve
    /// to the same pack stay interchangeable); keys differing across an
    /// edit refuse reuse (`Engine::incremental_edit_with_region`), the
    /// lezer strict-mode discipline (§2.8). The digest mixes a domain
    /// tag distinct from [`ContextHash::around`]'s flank tags, so a
    /// region key never collides with a token-flank key by construction.
    #[must_use]
    pub fn region(language: &str) -> Self {
        Self(fnv1a(&[3, 0]).wrapping_add(fnv1a(language.as_bytes())))
    }
}

/// FNV-1a over a token kind (full `u16`, both bytes — a high kind never
/// collapses onto a low one) mixed with a one-byte domain tag.
fn fnv1a_kind(kind: u16, tag: u8) -> u64 {
    let le = kind.to_le_bytes();
    fnv1a(&[le[0], le[1], tag])
}

/// The reuse decision point: the position a fragment would splice back
/// at, plus the context hash its safety predicates compare.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReuseCursor {
    /// Token index in the old stream the fragment lands at.
    pub index: usize,
    /// The context hash the fragment must reproduce.
    pub context: ContextHash,
}

/// Fast-path and reuse accounting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Stats {
    /// Fast-path splices (no full relex) — the margin-window and the
    /// balanced-block paths.
    pub fast_path_hits: usize,
    /// Fast-path candidates the safety predicates rejected.
    pub fast_path_rejections: usize,
    /// Tokens surviving the edit untouched (before/after classes).
    pub reused_tokens: usize,
    /// Tokens the fallback relex produced.
    pub fresh_tokens: usize,
    /// Surviving tokens whose recorded parse states were verified
    /// against the fresh walk's states (the §7.7 state gate — ADR-005's
    /// stamps consumed by the reuse predicate list). Zero when no state
    /// tables were supplied.
    pub state_checked_tokens: usize,
}

/// Why a fast-path candidate fell back to the full relex.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rejection {
    /// More than one token overlapped the edited range.
    MultiTokenDamage,
    /// The window relex did not tile the window exactly.
    WindowNotTiled,
    /// The relexed window's flank kinds disagree with the old context.
    ContextMismatch,
    /// The recorded parse states of the surviving tokens disagree with
    /// the fresh walk's states at the same positions (the §7.7 state
    /// gate): the stamps the old stream carried were derived under a
    /// different grammar revision than the fresh states — the reuse
    /// credit is refused, exactly like tree-sitter rejecting a reusable
    /// node whose stored `parse_state` no longer matches the stack top.
    StateMismatch,
    /// The region's §16.C.2 switch key disagrees between the old and
    /// fresh walks (the fence's info string now resolves to a different
    /// pack, so the region switched grammars): the old stream was
    /// produced in the old region pack's kind space, the fresh walk
    /// runs in the new pack's — reuse across the switch would splice
    /// token kinds across kind spaces. The reuse credit is refused
    /// (lezer's strict context-hash refusal, §2.8: "strict mode refuses
    /// reuse when hashes differ"); the caller drops the old region tree
    /// and parses the region fresh under its new pack. The returned
    /// stream is unchanged (every path already equals a fresh lex — the
    /// issue 030 equivalence gate).
    RegionSwitch,
    /// The region's root rule is a declared speculative-parse boundary
    /// (§5.4 row 3's `fragile="true"`): §7.7's `!is_fragile` reuse
    /// predicate refuses the credit outright, exactly like tree-sitter
    /// rejecting a reusable node with `is_fragile` set and lezer's
    /// strict mode refusing a boundary subtree — the region may hold
    /// the alternative reading, so splicing its old stream across an
    /// edit risks the wrong interpretation. The caller drops the old
    /// region tree and parses the region fresh. The returned stream is
    /// unchanged (the issue 030 equivalence gate).
    FragileRegion,
    /// The edit's window intrudes into the region's recorded lookahead
    /// margin (§7.7 step 4's lezer predicate, §5.4 row 3's `margin`
    /// annotation): the region's parse peeked past its own tokens, the
    /// peeked bytes just changed, so a reparse of the region could
    /// produce a different shape — reuse requires `end +
    /// recorded_lookahead_margin < fragment.to`, and the edit broke
    /// exactly that invariant. The reuse credit is refused (hit/reuse
    /// counters zeroed) and the returned stream stays fresh-lex-
    /// identical (the issue 030 equivalence gate): the caller drops the
    /// old region tree and parses the region fresh. An edit beyond the
    /// recorded margin leaves the peeked bytes untouched and the gate
    /// adds nothing.
    LookaheadMargin,
    /// The region's root rule is not a declared reuse boundary (§5.4
    /// row 3's `reuse="true"` — §6.1 pass 9's reuse-boundary
    /// selection, §5.3's incremental block "value is cheap; objects/
    /// arrays are worth reusing", §7.4's `is_reuse_boundary` "valid
    /// entry state for subtree reuse"): the host keys its
    /// subtree-reuse bookkeeping on declared boundaries, and this
    /// region is not one. Unlike the safety predicates above, the
    /// refusal is a selection, not a soundness verdict — the stream is
    /// exactly as trustworthy as ever; reusing it is simply not what
    /// the grammar declared worth reusing, so the credit is refused
    /// (hit/reuse counters zeroed) and the returned stream stays
    /// fresh-lex-identical (the issue 030 equivalence gate): the
    /// caller reparses the region fresh instead of splicing. The
    /// annotation reaches the host through the lowering's descriptors
    /// (`RuleDesc::reuse`) and the emitted crate's `REUSE_RULE_KINDS`
    /// table — the `FRAGILE_RULE_KINDS` discipline inverted: the
    /// fragile table lists the regions that must not reuse, this one
    /// lists the regions worth reusing. An existing, more specific
    /// refusal ([`Rejection::RegionSwitch`]) stands.
    UndeclaredReuseBoundary,
}

/// The engine's product: the new token stream, the stats, and the
/// changed byte ranges.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    /// The new token stream (equal to a full lex of the new source).
    pub tokens: Vec<(u16, Range<u32>)>,
    /// Fast-path / reuse accounting.
    pub stats: Stats,
    /// The first safety predicate that rejected the fast path, if any.
    pub rejection: Option<Rejection>,
    /// Byte ranges of the new source that differ from the old stream.
    pub changed: Vec<Range<usize>>,
}

/// The incremental engine over a [`Lexer`].
pub struct Engine<'l> {
    /// The token oracle (a pack's parse ranges, a standalone lexer…).
    pub lexer: &'l dyn Lexer,
}

impl Engine<'_> {
    /// Build the new token stream for `old_tokens` after `edit`.
    #[must_use]
    pub fn incremental_edit(
        &self,
        old_source: &str,
        old_tokens: &[(u16, Range<u32>)],
        edit: Edit,
    ) -> Outcome {
        self.incremental_edit_with_brackets(old_source, old_tokens, edit, &[])
    }

    /// Build the new token stream for `old_tokens` after `edit`, with
    /// the §7.7 fast path 2 enabled: when the damage spans several
    /// tokens but sits inside a bracket-balanced block (one
    /// `(opener, closer)` kind pair per block family — JSON's braces and
    /// brackets, a language's parens), only that block relexes and the
    /// splice keeps the whole stream outside it. Every rejection falls
    /// through to the full relex — the method is a pure accelerator, so
    /// the result equals [`Engine::incremental_edit`]'s for every input.
    ///
    /// Pass `&[]` for the margin-window-only behavior (what
    /// [`Engine::incremental_edit`] does).
    #[must_use]
    pub fn incremental_edit_with_brackets(
        &self,
        old_source: &str,
        old_tokens: &[(u16, Range<u32>)],
        edit: Edit,
        brackets: &[(u16, u16)],
    ) -> Outcome {
        let edit = edit.normalize(old_source.len());
        let new_source = edit.apply(old_source);
        let delta = edit.delta();

        // Byte-position split: the last token ending at/before the edit
        // (left flank) and the first starting at/after it (right flank).
        // Everything strictly between is the damaged window.
        let left_index = old_tokens
            .iter()
            .rposition(|(_, r)| (r.end as usize) <= edit.start);
        let right_index = old_tokens
            .iter()
            .position(|(_, r)| (r.start as usize) >= edit.end);
        let window: Range<usize> =
            left_index.map_or(0, |i| i + 1)..right_index.unwrap_or(old_tokens.len());

        // Fast path 1: at most one damaged token, relex the margin window.
        if window.end - window.start <= 1 {
            match self.try_fast_path(
                old_source,
                &new_source,
                old_tokens,
                left_index,
                right_index,
                delta,
            ) {
                Ok(tokens) => {
                    let changed = changed_ranges(old_tokens, old_source, &tokens, &new_source);
                    return Outcome {
                        stats: Stats {
                            fast_path_hits: 1,
                            reused_tokens: old_tokens.len() - window.len(),
                            ..Stats::default()
                        },
                        rejection: None,
                        changed,
                        tokens,
                    };
                }
                Err(rejection) => {
                    let tokens = self.fallback(&new_source);
                    let changed = changed_ranges(old_tokens, old_source, &tokens, &new_source);
                    return Outcome {
                        stats: Stats {
                            fast_path_rejections: 1,
                            fresh_tokens: tokens.len(),
                            ..Stats::default()
                        },
                        rejection: Some(rejection),
                        changed,
                        tokens,
                    };
                }
            }
        }

        // Fast path 2 (§7.7): multi-token damage inside a balanced
        // block — the block relexes alone.
        if let Some(tokens) = self.try_block_path(
            old_source,
            &new_source,
            old_tokens,
            &window,
            delta,
            brackets,
        ) {
            let changed = changed_ranges(old_tokens, old_source, &tokens, &new_source);
            return Outcome {
                stats: Stats {
                    fast_path_hits: 1,
                    reused_tokens: old_tokens.len() - window.len(),
                    ..Stats::default()
                },
                rejection: None,
                changed,
                tokens,
            };
        }

        // Fallback: uncontained multi-token damage — full relex; count
        // survivors.
        let tokens = self.fallback(&new_source);
        let mut reused = 0_usize;
        for (index, (kind, range)) in old_tokens.iter().enumerate() {
            if window.start <= index && index < window.end {
                continue;
            }
            let shifted = shift_range(range, delta);
            if tokens
                .iter()
                .any(|(k, r)| *k == *kind && r.start == shifted.start && r.end == shifted.end)
            {
                reused += 1;
            }
        }
        let changed = changed_ranges(old_tokens, old_source, &tokens, &new_source);
        Outcome {
            stats: Stats {
                reused_tokens: reused,
                fresh_tokens: tokens.len(),
                ..Stats::default()
            },
            rejection: Some(Rejection::MultiTokenDamage),
            changed,
            tokens,
        }
    }

    /// Build the new token stream for `old_tokens` after `edit`, with the
    /// §7.7 state gate enabled: `old_states` (parallel to `old_tokens`)
    /// are the per-token pre-shift states the shadow walk stamped the
    /// OLD stream with (`lr_shadow::stamp::shift_states`); `new_states`
    /// (parallel to the fresh full lex of the new source) are the fresh
    /// walk's states. Every old token that survives the edit — its
    /// content appears in the fresh stream at its aligned position
    /// (unchanged before the edit, delta-shifted after) — must carry the
    /// SAME state in both walks.
    ///
    /// The gate is ADR-005's reuse contract consumed: state stamps are
    /// derived per grammar revision, so a disagreement means the old
    /// annotations are stale (e.g. the grammar changed between the two
    /// walks) and the reuse credit is refused
    /// ([`Rejection::StateMismatch`], hit/reuse counters zeroed) —
    /// tree-sitter rejecting a reusable node whose stored `parse_state`
    /// no longer matches the stack top. The returned stream is
    /// unchanged (every path already equals a fresh lex — the issue 030
    /// equivalence gate); the refusal is the caller's signal to drop
    /// old-side derived data. A mismatch on a path that already fell
    /// back reports the more specific [`Rejection::StateMismatch`].
    ///
    /// Length-mismatched state tables (or empty ones) are an unstamped
    /// feed: the gate is skipped and the outcome is
    /// [`Engine::incremental_edit_with_brackets`]'s, byte for byte. The
    /// gate costs one internal fresh lex of the new source for the
    /// alignment (the caller derives `new_states` from that same walk).
    #[must_use]
    pub fn incremental_edit_with_states(
        &self,
        old_source: &str,
        old_tokens: &[(u16, Range<u32>)],
        old_states: &[u32],
        edit: Edit,
        brackets: &[(u16, u16)],
        new_states: &[u32],
    ) -> Outcome {
        let mut outcome =
            self.incremental_edit_with_brackets(old_source, old_tokens, edit.clone(), brackets);
        let edit = edit.normalize(old_source.len());
        if old_states.len() != old_tokens.len() {
            return outcome; // unstamped old stream — gate skipped
        }
        let new_source = edit.apply(old_source);
        let fresh = self.fallback(&new_source);
        if new_states.len() != fresh.len() {
            return outcome; // unstamped fresh walk — gate skipped
        }
        let edit_start = edit.start as u32;
        let edit_end = edit.end as u32;
        let delta = edit.delta();
        // Two-pointer survivor alignment: survivors appear in the fresh
        // stream in old order, so a moving cursor finds each one without
        // rescanning.
        let mut cursor = 0_usize;
        let mut checked = 0_usize;
        let mut mismatch = false;
        for (index, (kind, range)) in old_tokens.iter().enumerate() {
            let expected = if range.end <= edit_start {
                range.clone()
            } else if range.start >= edit_end {
                shift_range(range, delta)
            } else {
                continue; // damaged: the window relex produced it fresh
            };
            while cursor < fresh.len() && !(fresh[cursor].0 == *kind && fresh[cursor].1 == expected)
            {
                cursor += 1;
            }
            if cursor >= fresh.len() {
                continue; // did not survive the splice — nothing to compare
            }
            checked += 1;
            if old_states[index] != new_states[cursor] {
                mismatch = true;
            }
            cursor += 1;
        }
        outcome.stats.state_checked_tokens = checked;
        if mismatch {
            outcome.rejection = Some(Rejection::StateMismatch);
            outcome.stats.fast_path_hits = 0;
            outcome.stats.reused_tokens = 0;
        }
        outcome
    }

    /// Build the new token stream for `old_tokens` after `edit`, with
    /// the §16.C.2 region-switch gate enabled (the context-hash half of
    /// the per-region grammar switch): `old_region` is the switch key
    /// the OLD stream was produced under ([`ContextHash::region`] of
    /// the pack the switch resolved for the fenced region — its kind
    /// space), `new_region` the key the fresh walk runs under. Equal
    /// keys behave exactly like [`Engine::incremental_edit_with_brackets`],
    /// byte for byte; differing keys refuse the reuse credit
    /// ([`Rejection::RegionSwitch`], hit/reuse counters zeroed) — the
    /// fence's info string now resolves to a different pack, so reusing
    /// old-stream tokens would splice kinds across kind spaces. The
    /// lezer discipline (§2.8: "strict mode refuses reuse when hashes
    /// differ") applied to §16.C.2's "per-region grammar switch with
    /// context hashes": the switch landed in the registry's
    /// `parse_code_regions`; this gate is its context-hash half, the
    /// CHANGELOG entry's named "remains future work".
    ///
    /// The returned stream is unchanged (every path already equals a
    /// fresh lex — the issue 030 equivalence gate); the refusal is the
    /// caller's signal to drop the old region tree and parse the region
    /// fresh under its new pack. A refusal on a path that already fell
    /// back reports the more specific [`Rejection::RegionSwitch`] (the
    /// state gate's discipline). Keys are the caller's alignment
    /// contract: pair old and new regions through the registry's
    /// switch report (`parse_code_regions` on both documents, paired
    /// in document order) — a mispairing can only refuse reuse, never
    /// corrupt the stream, so conservative pairing is sound.
    #[must_use]
    pub fn incremental_edit_with_region(
        &self,
        old_source: &str,
        old_tokens: &[(u16, Range<u32>)],
        old_region: ContextHash,
        edit: Edit,
        brackets: &[(u16, u16)],
        new_region: ContextHash,
    ) -> Outcome {
        let mut outcome =
            self.incremental_edit_with_brackets(old_source, old_tokens, edit, brackets);
        if old_region != new_region {
            outcome.rejection = Some(Rejection::RegionSwitch);
            outcome.stats.fast_path_hits = 0;
            outcome.stats.reused_tokens = 0;
        }
        outcome
    }

    /// The §7.7 `!is_fragile` reuse predicate on the region seam: a
    /// region whose root rule the grammar declares `fragile="true"` (a
    /// speculative-parse boundary — the annotation reaches the host
    /// through the lowering's descriptors and the emitted crate's
    /// `FRAGILE_RULE_KINDS` table) never reuses. The reuse credit is
    /// refused ([`Rejection::FragileRegion`], hit/reuse counters
    /// zeroed) and the returned stream stays fresh-lex-identical — the
    /// refusal is the caller's signal to drop the old region tree and
    /// reparse the region fresh. An existing
    /// [`Rejection::RegionSwitch`] stands (the stronger, more specific
    /// predicate; the state gate's discipline).
    #[must_use]
    pub fn incremental_edit_with_region_safety(
        &self,
        old_source: &str,
        old_tokens: &[(u16, Range<u32>)],
        old_region: ContextHash,
        edit: Edit,
        brackets: &[(u16, u16)],
        new_region: ContextHash,
        old_fragile: bool,
    ) -> Outcome {
        let mut outcome = self.incremental_edit_with_region(
            old_source, old_tokens, old_region, edit, brackets, new_region,
        );
        if old_fragile && outcome.rejection.is_none() {
            outcome.rejection = Some(Rejection::FragileRegion);
            outcome.stats.fast_path_hits = 0;
            outcome.stats.reused_tokens = 0;
        }
        outcome
    }

    /// The §7.7 lezer lookahead-margin predicate on the region seam
    /// (§5.4 row 3's `margin` annotation, the row's remaining datum
    /// after `@reuse`/`@fragile`/`context_key`). Two inputs ride from
    /// the host's reuse bookkeeping, the lezer per-node record made
    /// concrete:
    ///
    /// - `region_end` — one past the reused region's last consumed
    ///   token (the subtree boundary the host reuses up to; for the
    ///   whole-stream region gates that is the last token's end);
    /// - `recorded_lookahead` — how many bytes past `region_end` the
    ///   region's parse peeked without consuming (lezer's per-node
    ///   recorded `lookAhead` prop, §2.8 — the conservative v0 reading
    ///   of the rule's declared `margin=…` from `RuleDesc::margin` /
    ///   the emitted crate's `RULE_MARGINS` table, which over-refuses
    ///   only inside the declared window and is therefore sound).
    ///
    /// The reuse predicate is §7.7's "`end + recorded_lookahead_margin
    /// < fragment.to`": the peeked window
    /// `[region_end, region_end + recorded_lookahead)` must stay
    /// untouched for the region's old stream to stand. An edit whose
    /// window intrudes into it refuses the reuse credit
    /// ([`Rejection::LookaheadMargin`], hit/reuse counters zeroed) —
    /// the region's parse depended on bytes that just changed — while
    /// the returned stream stays fresh-lex-identical (the issue 030
    /// equivalence gate): the caller drops the old region tree and
    /// parses the region fresh. The gate earns its keep exactly where
    /// the token machinery cannot see the damage: a whitespace-only
    /// edit inside the peeked gap leaves every token kind and span
    /// intact (the margin-window fast path would credit it), but the
    /// region's parse consumed those bytes as lookahead, so a reparse
    /// could shape the region differently. The boundary convention
    /// mirrors the engine's own damage classification: an edit that
    /// only touches the window's left edge without entering it (the
    /// convention that lets a token ending exactly at `edit.start`
    /// survive) does not refuse. `recorded_lookahead == 0` is inert —
    /// the gate adds nothing, byte for byte
    /// [`Engine::incremental_edit_with_region`]'s outcome. An existing
    /// [`Rejection::RegionSwitch`] stands (the stronger, more specific
    /// predicate; the fragile gate's discipline).
    #[must_use]
    pub fn incremental_edit_with_region_margin(
        &self,
        old_source: &str,
        old_tokens: &[(u16, Range<u32>)],
        old_region: ContextHash,
        edit: Edit,
        brackets: &[(u16, u16)],
        new_region: ContextHash,
        region_end: u32,
        recorded_lookahead: u32,
    ) -> Outcome {
        let mut outcome = self.incremental_edit_with_region(
            old_source,
            old_tokens,
            old_region,
            edit.clone(),
            brackets,
            new_region,
        );
        if recorded_lookahead == 0 || outcome.rejection.is_some() {
            return outcome;
        }
        let edit = edit.normalize(old_source.len());
        let edit_start = edit.start as u32;
        let edit_end = edit.end as u32;
        if edit_start < region_end.saturating_add(recorded_lookahead) && edit_end > region_end {
            outcome.rejection = Some(Rejection::LookaheadMargin);
            outcome.stats.fast_path_hits = 0;
            outcome.stats.reused_tokens = 0;
        }
        outcome
    }

    /// §6.1 pass 9's reuse-boundary selection on the region seam (§5.4
    /// row 3's `reuse` annotation, the row's first datum): a region
    /// whose root rule the grammar declares `reuse="true"` is a
    /// declared reuse boundary — §7.4's `is_reuse_boundary` "valid
    /// entry state for subtree reuse", §5.3's incremental block
    /// ("reuse = [object, array] // value is cheap; objects/arrays are
    /// worth reusing") — and keeps the reuse credit. A region rooted
    /// outside the declared boundaries is refused the credit
    /// ([`Rejection::UndeclaredReuseBoundary`], hit/reuse counters
    /// zeroed) while the returned stream stays fresh-lex-identical —
    /// the refusal is the caller's signal to reparse the region fresh
    /// instead of keying subtree-reuse bookkeeping on it. The
    /// annotation reaches the host through the lowering's descriptors
    /// and the emitted crate's `REUSE_RULE_KINDS` table.
    ///
    /// `old_boundary` is the host's resolved bit for the OLD region
    /// (its root kind ∈ the declared boundary kinds). `true` is inert —
    /// the gate adds nothing, byte for byte
    /// [`Engine::incremental_edit_with_region`]'s outcome — so an
    /// unannotated grammar's host (every region a boundary, the §5.4
    /// default-inference column's statement/block-level reuse) keeps
    /// today's behavior exactly. An existing, more specific refusal
    /// ([`Rejection::RegionSwitch`]) stands (the fragile gate's
    /// discipline); compose with the fragile/margin gates for §7.7's
    /// full predicate list, the same caller-side composition every
    /// region gate uses.
    #[must_use]
    pub fn incremental_edit_with_region_boundary(
        &self,
        old_source: &str,
        old_tokens: &[(u16, Range<u32>)],
        old_region: ContextHash,
        edit: Edit,
        brackets: &[(u16, u16)],
        new_region: ContextHash,
        old_boundary: bool,
    ) -> Outcome {
        let mut outcome = self.incremental_edit_with_region(
            old_source, old_tokens, old_region, edit, brackets, new_region,
        );
        if !old_boundary && outcome.rejection.is_none() {
            outcome.rejection = Some(Rejection::UndeclaredReuseBoundary);
            outcome.stats.fast_path_hits = 0;
            outcome.stats.reused_tokens = 0;
        }
        outcome
    }

    /// The §7.7 balanced-block fast path: the smallest bracket-balanced
    /// region enclosing the damaged window relexes alone. The safety
    /// predicates mirror the margin window's discipline — the block
    /// relex must tile the block exactly, stay error-free, reproduce
    /// the boundary tokens' kinds AND texts, and balance per the pair
    /// table (interleaved pairs reject). `None` = fall through to the
    /// full relex, never a wrong stream.
    fn try_block_path(
        &self,
        old_source: &str,
        new_source: &str,
        old_tokens: &[(u16, Range<u32>)],
        window: &Range<usize>,
        delta: i64,
        brackets: &[(u16, u16)],
    ) -> Option<Vec<(u16, Range<u32>)>> {
        // The expected closer when `kind` is an opener, and the matched
        // opener when `kind` is a closer.
        let expected_closer_of = |kind: u16| {
            brackets
                .iter()
                .find(|(opener, _)| *opener == kind)
                .map(|(_, closer)| *closer)
        };
        let matched_opener_of = |kind: u16| {
            brackets
                .iter()
                .find(|(_, closer)| *closer == kind)
                .map(|(opener, _)| *opener)
        };

        // 1. The nearest enclosing opener at or left of the window. A
        //    closer reached first means the damage abuts an unbalanced
        //    region — no clean block.
        let mut lo = None;
        for index in (0..window.start).rev() {
            let kind = old_tokens[index].0;
            if expected_closer_of(kind).is_some() {
                // An opener: the nearest enclosing block starts here.
                lo = Some(index);
                break;
            }
            if matched_opener_of(kind).is_some() {
                // A bare closer: the damage abuts an unbalanced region.
                return None;
            }
        }
        let lo = lo?;

        // 2. Match the opener's closer with a stack of expected closers
        //    (nested blocks and interleaved pairs both reject). The
        //    closer must sit at/after the window's end — the whole
        //    damage is inside the block.
        let mut stack: Vec<u16> = Vec::new();
        stack.push(expected_closer_of(old_tokens[lo].0)?);
        let mut hi = None;
        for (index, (kind, _)) in old_tokens.iter().enumerate().skip(lo + 1) {
            if let Some(closer) = expected_closer_of(*kind) {
                stack.push(closer);
            } else if matched_opener_of(*kind).is_some() {
                // The seen closer must be the innermost opener's closer.
                if stack.pop()? != *kind {
                    return None;
                }
                if stack.is_empty() {
                    hi = Some(index);
                    break;
                }
            }
        }
        let hi = hi?;
        if hi < window.end {
            return None;
        }

        // 3. The block's byte span in the NEW source (the boundary bytes
        //    are untouched by containment — the edit sits inside
        //    `(lo.end, hi.start)` — so only the closer shifts).
        let lo_start = old_tokens[lo].1.start as usize;
        let new_hi_end_i = i64::from(old_tokens[hi].1.end) + delta;
        let new_hi_end = usize::try_from(new_hi_end_i.max(0)).ok()?;
        if new_hi_end > new_source.len() || lo_start > new_source.len() {
            return None;
        }
        let text = &new_source[lo_start..new_hi_end];

        // 4. Relex + predicates.
        let relexed = self.lexer.lex(text);
        if relexed.is_empty()
            || relexed
                .last()
                .is_none_or(|(_, r)| r.end as usize != text.len())
        {
            return None;
        }
        if relexed
            .iter()
            .any(|(kind, _)| *kind == runtime_core::ERROR_KIND)
        {
            return None;
        }
        // The boundary tokens keep their kinds AND texts (the
        // context-hash discipline made concrete): an interior string
        // that swallowed its closer changes the block's boundary shape
        // and is rejected here.
        let (first_kind, first_range) = relexed.first()?;
        if *first_kind != old_tokens[lo].0
            || flank_text(text, first_range) != flank_text(old_source, &old_tokens[lo].1)
        {
            return None;
        }
        let (last_kind, last_range) = relexed.last()?;
        if *last_kind != old_tokens[hi].0
            || flank_text(text, last_range) != flank_text(old_source, &old_tokens[hi].1)
        {
            return None;
        }
        // 5. The relexed block balances per the pair table: the stack
        //    empties exactly at the final token.
        let mut depth: Vec<u16> = Vec::new();
        for (index, (kind, _)) in relexed.iter().enumerate() {
            if let Some(closer) = expected_closer_of(*kind) {
                depth.push(closer);
            } else if matched_opener_of(*kind).is_some() {
                if depth.pop()? != *kind {
                    return None;
                }
                if depth.is_empty() && index + 1 != relexed.len() {
                    return None;
                }
            }
        }
        if !depth.is_empty() {
            return None;
        }

        // 6. Splice: the kept prefix, the whole relexed block, the
        //    shifted tail.
        let mut out: Vec<(u16, Range<u32>)> = Vec::with_capacity(old_tokens.len() + 2);
        for (kind, range) in &old_tokens[..lo] {
            out.push((*kind, range.clone()));
        }
        for (kind, range) in &relexed {
            let start = u32::try_from(range.start as usize + lo_start).unwrap_or(u32::MAX);
            let end = u32::try_from(range.end as usize + lo_start).unwrap_or(u32::MAX);
            out.push((*kind, start..end));
        }
        for (kind, range) in &old_tokens[hi + 1..] {
            out.push((*kind, shift_range(range, delta)));
        }
        Some(out)
    }

    /// The margin-window fast path. The window is the damaged zone
    /// between the flanks; the safety relex covers ONE EXTRA old token
    /// on each side, and the splice is accepted only when the wide
    /// window tiles and its outer tokens keep their old kinds AND texts
    /// (an adjacent edit that merges into a flank changes its text and
    /// is rejected — the context-hash discipline).
    fn try_fast_path(
        &self,
        old_source: &str,
        new_source: &str,
        old_tokens: &[(u16, Range<u32>)],
        left_index: Option<usize>,
        right_index: Option<usize>,
        delta: i64,
    ) -> Result<Vec<(u16, Range<u32>)>, Rejection> {
        // One extra token of margin beyond the flanks.
        let outer_left = left_index.and_then(|i| i.checked_sub(1));
        let outer_right = right_index
            .filter(|i| *i + 1 < old_tokens.len())
            .map(|i| i + 1);
        let lo = outer_left.map_or(0, |i| old_tokens[i].1.start as usize);
        let old_hi = outer_right.map_or(old_source.len(), |i| old_tokens[i].1.end as usize);
        let hi_new = usize::try_from(i64::from(u32::try_from(old_hi).unwrap_or(u32::MAX)) + delta)
            .map_err(|_| Rejection::WindowNotTiled)?;
        if hi_new > new_source.len() || lo > hi_new {
            return Err(Rejection::WindowNotTiled);
        }
        let text = &new_source[lo..hi_new];
        let relexed = self.lexer.lex(text);
        // Predicate 1: the wide window tiles exactly.
        let tiled = relexed
            .last()
            .is_some_and(|(_, r)| r.end as usize == text.len())
            || (relexed.is_empty() && text.is_empty());
        if !tiled {
            return Err(Rejection::WindowNotTiled);
        }
        // Predicate 2: the fragment must be error-free — an ERROR token
        // inside the window means the out-of-context fragment parse
        // could not interpret the region (e.g. a `]` that only makes
        // sense with the preceding header).
        if relexed.iter().any(|(k, _)| *k == runtime_core::ERROR_KIND) {
            return Err(Rejection::ContextMismatch);
        }
        // Predicate 3: the outer tokens keep their kinds AND texts (the
        // context hash made concrete — a merged/extended flank fails).
        if let Some(oi) = outer_left {
            let (okind, orange) = &old_tokens[oi];
            match relexed.first() {
                Some((k, r))
                    if *k == *okind && flank_text(text, r) == flank_text(old_source, orange) =>
                {
                    let _ = r;
                }
                _ => return Err(Rejection::ContextMismatch),
            }
        }
        if let Some(oi) = outer_right {
            let (okind, orange) = &old_tokens[oi];
            match relexed.last() {
                Some((k, r))
                    if *k == *okind && flank_text(text, r) == flank_text(old_source, orange) =>
                {
                    // the outer right token must also be the LAST one
                }
                _ => return Err(Rejection::ContextMismatch),
            }
            if relexed.is_empty() {
                return Err(Rejection::ContextMismatch);
            }
        }
        // Splice: everything before the wide window, then the WHOLE
        // wide relex (its outer tokens were just verified identical to
        // the old ones), then the shifted tail.
        let mut out: Vec<(u16, Range<u32>)> = Vec::with_capacity(old_tokens.len() + 2);
        for (kind, range) in &old_tokens[..outer_left.unwrap_or(0)] {
            out.push((*kind, range.clone()));
        }
        for (kind, range) in &relexed {
            let start = u32::try_from(range.start as usize + lo).unwrap_or(u32::MAX);
            let end = u32::try_from(range.end as usize + lo).unwrap_or(u32::MAX);
            out.push((*kind, start..end));
        }
        // The tail resumes past the wide window's coverage (old_hi).
        let tail_start = outer_right.map_or_else(
            || {
                old_tokens
                    .iter()
                    .position(|(_, r)| (r.start as usize) >= old_hi)
                    .unwrap_or(old_tokens.len())
            },
            |i| i + 1,
        );
        for (kind, range) in &old_tokens[tail_start..] {
            out.push((*kind, shift_range(range, delta)));
        }
        Ok(out)
    }

    /// The full relex fallback.
    fn fallback(&self, new_source: &str) -> Vec<(u16, Range<u32>)> {
        self.lexer.lex(new_source)
    }
}

/// The text of a token range, clipped to the source.
fn flank_text<'a>(source: &'a str, r: &Range<u32>) -> &'a str {
    let start = (r.start as usize).min(source.len());
    let end = (r.end as usize).min(source.len()).max(start);
    &source[start..end]
}

/// Shift a range by the edit delta (positions past the edit move).
#[must_use]
pub fn shift_range(range: &Range<u32>, delta: i64) -> Range<u32> {
    let shift = |v: u32| -> u32 {
        let shifted = i64::from(v) + delta;
        u32::try_from(shifted).unwrap_or(0)
    };
    shift(range.start)..shift(range.end)
}

/// Tree-granularity reuse: total bytes of green-tree tokens fully
/// outside the changed ranges (the `ReusedSubtree` accounting).
#[must_use]
pub fn reused_subtree_bytes(tokens: &[(u16, Range<u32>)], changed: &[Range<usize>]) -> usize {
    tokens
        .iter()
        .filter(|(_, range)| {
            let start = range.start as usize;
            let end = range.end as usize;
            !changed.iter().any(|c| c.start < end && start < c.end)
        })
        .map(|(_, range)| (range.end - range.start) as usize)
        .sum()
}
