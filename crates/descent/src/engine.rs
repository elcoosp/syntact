//! The descent engine (issue 023): interprets [`Desc`]riptors over a
//! token feed, emitting the event protocol with the reference contract —
//! clean token ranges, gap-covering trivia records, error nodes with
//! guaranteed progress.

use std::ops::Range;

use runtime_core::diagnostic::{ErrorSite, RepairProvenance, Severity, TokenSet};
use runtime_core::events::Event;
use runtime_core::{ERROR_KIND, MISSING_KIND};

use crate::desc::{Desc, Pat};
use crate::superinstr::SuperSet;

/// The index into the diagnostic side table meaning "syntax error" (the
/// only message the v0 engine emits; the §7.5 expected-set enrichment
/// rides [`Run::error_sites`]).
pub const DIAG_SYNTAX: u32 = 0;

/// One mode-hook crossing recorded from the pinned rule hooks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModeCrossing {
    /// The pinned mode id.
    pub mode: u16,
    /// `true` on rule entry (mode entered), `false` on exit.
    pub enter: bool,
    /// The token-feed index at the crossing.
    pub at: usize,
}

/// The output of one engine run — the reference-parser contract.
/// (`PartialEq`/`Eq` support the conformance gates: a fused superinstruction
/// run must equal the generic run byte for byte, `tests/superinstr.rs`.)
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Run {
    /// Raw events (no implicit root; wrap before [`crate::green_tree`]).
    pub events: Vec<Event>,
    /// Clean token ranges parallel to token events (DFS order).
    pub tokens: Vec<(u16, Range<u32>)>,
    /// Trivia records covering every gap (`(range, trailing)`).
    pub trivia: Vec<(Range<u32>, bool)>,
    /// Number of syntax errors (each has an `Event::Error`).
    pub errors: usize,
    /// The §7.5 expected-set side table: one entry per emitted
    /// `Event::Error`, in order — the mismatch-point expectation
    /// (severity, repair provenance, expected kinds, end-of-input
    /// flag). The run's events stay unchanged; this is the carrier the
    /// host renders "expected one of …" from.
    pub error_sites: Vec<ErrorSite>,
    /// Mode-hook crossings in encounter order.
    pub modes: Vec<ModeCrossing>,
}

/// Interpreter state.
struct Engine<'d, 'f, 's> {
    desc: &'d Desc,
    /// The token feed: `(kind, clean range)`, non-overlapping, ascending.
    feed: &'f [(u16, Range<u32>)],
    source: &'f str,
    /// Cursor into `feed`.
    pos: usize,
    /// End of the last emitted span (trivia fills the gaps).
    last_end: u32,
    run: Run,
    /// The mismatch-point expectation (§7.5): overwritten at every
    /// `Tok`/`Peek`/`PeekSet`/`Alt`-exhaustion failure, read by the
    /// recovery layer when it emits an error site. The deepest failure
    /// before a recovery is the informative one.
    expected_here: TokenSet,
    /// The mined superinstruction table (`None` = the generic interpreter,
    /// zero fast-path overhead).
    supers: Option<&'s SuperSet>,
}

/// Interpret `desc` over `feed`, producing the full run (events, clean
/// token ranges, trivia records, error count, mode crossings).
///
/// The feed must be non-overlapping ascending clean ranges (a lexgen
/// scanner over non-trivia tokens, or a hand lexer with the same
/// discipline — see `packs_json::reference`).
#[must_use]
pub fn parse_events(desc: &Desc, feed: &[(u16, Range<u32>)], source: &str) -> Run {
    parse_events_with(desc, feed, source, None)
}

/// Interpret `desc` over `feed` with a mined superinstruction table
/// ([`crate::superinstr::mine`]): leading token-shift runs whose adjacent
/// pairs are hot execute as one fused dispatch. The output contract is the
/// generic [`parse_events`] run, byte for byte — the conformance gate is
/// pinned by `tests/superinstr.rs` (roadmap §10.2).
#[must_use]
pub fn parse_events_with(
    desc: &Desc,
    feed: &[(u16, Range<u32>)],
    source: &str,
    supers: Option<&SuperSet>,
) -> Run {
    let mut engine = Engine {
        desc,
        feed,
        source,
        pos: 0,
        last_end: 0,
        run: Run::default(),
        expected_here: TokenSet::EMPTY,
        supers,
    };
    let _ = engine.pat(&desc.start, &[]);
    engine.fill_trivia();
    engine.run
}

impl Engine<'_, '_, '_> {
    /// Snapshot for backtracking (`Alt`/`Opt`/`Seq` rollback).
    fn mark(&self) -> (usize, usize, usize, u32) {
        (
            self.pos,
            self.run.events.len(),
            self.run.tokens.len(),
            self.last_end,
        )
    }

    fn reset(&mut self, mark: (usize, usize, usize, u32)) {
        self.pos = mark.0;
        self.run.events.truncate(mark.1);
        self.run.tokens.truncate(mark.2);
        self.last_end = mark.3;
    }

    /// Emit the pending trivia gap `[last_end, next_start)` (if any).
    fn fill_trivia(&mut self) {
        let start = self.last_end;
        let end = self.feed.get(self.pos).map_or(
            u32::try_from(self.source.len()).unwrap_or(u32::MAX),
            |(_, r)| r.start,
        );
        if end > start {
            let text = &self.source[start as usize..end as usize];
            let trailing = !text.contains('\n');
            self.run.trivia.push((start..end, trailing));
        }
    }

    /// Consume feed token `self.pos` as a Token event.
    fn bump(&mut self) -> bool {
        let Some((kind, range)) = self.feed.get(self.pos) else {
            return false;
        };
        self.fill_trivia();
        self.run.events.push(Event::Token {
            kind: *kind,
            n_raw: 1,
        });
        self.run.tokens.push((*kind, range.clone()));
        self.last_end = range.end;
        self.pos += 1;
        true
    }

    /// The fused token-shift superinstruction (§10.2): consume each
    /// expected kind in order — emitting exactly what per-token
    /// `Pat::Tok` dispatches would — and stop at the first mismatch,
    /// keeping the committed prefix (the `Seq` discipline). The shift
    /// checks and consumes in ONE feed lookup per token (the generic
    /// path pays two: the `Tok` match plus [`Engine::bump`]'s own
    /// `get`), which is where the fused dispatch's win lives.
    fn token_run(&mut self, items: &[Pat]) -> bool {
        for item in items {
            let Pat::Tok(expected) = item else {
                return false; // unreachable: a hot run is all-`Tok` by construction
            };
            let Some((kind, range)) = self.feed.get(self.pos) else {
                // Same expectation the generic `Tok` dispatch records at
                // EOF, so the fused run's error sites equal the generic
                // run's.
                self.expected_here = TokenSet::single(*expected);
                return false;
            };
            if kind != expected {
                self.expected_here = TokenSet::single(*expected);
                return false;
            }
            self.fill_trivia();
            self.run.events.push(Event::Token {
                kind: *kind,
                n_raw: 1,
            });
            self.run.tokens.push((*kind, range.clone()));
            self.last_end = range.end;
            self.pos += 1;
        }
        true
    }

    /// Recovery (issue 023 v0; calibrated in issue 026): emit an error,
    /// then either an ERROR node wrapping the offending token (junk the
    /// sync set does not protect — consuming it keeps every error making
    /// forward progress) or, for a missing mandatory item (EOF, or an
    /// enclosing closer the sync set protects), the §7.5 marker: the
    /// item becomes a zero-width token with an empty span at
    /// `prev_token_end` — biome/ruff's missing-marker convention, no
    /// empty ERROR region. The marker's kind is the declared insertion
    /// set's business (§5.4 row 2 / §5.3's `insert=[…]`): the first
    /// declared candidate materializes as a *typed* zero-width token (a
    /// missing `true`, not an opaque sentinel; author order = priority),
    /// and an empty declaration keeps the generic [`MISSING_KIND`] —
    /// byte-identical to the pre-declaration behavior. The §7.5 site
    /// rides along in both arms: severity, the provenance, and the
    /// mismatch-point expectation captured before anything is consumed.
    ///
    /// Auto-cold (roadmap §5.4 row 5's default column / §2.1's OXC
    /// discipline: error paths are annotated `#[cold]` with no
    /// grammar annotation required).
    #[cold]
    fn recover(&mut self, sync: &[u16], insert: &[u16], depth_budget: &mut u32) {
        let at_eof = self.feed.get(self.pos).is_none();
        let expected = self.expected_here;
        self.run.errors += 1;
        // The declared candidate the missing-item arm would materialize
        // (author order = priority); `None` keeps the generic sentinel.
        let declared = insert.first().copied();
        self.run.error_sites.push(ErrorSite {
            severity: Severity::Error,
            provenance: if declared.is_some() {
                RepairProvenance::DeclaredInsert
            } else {
                RepairProvenance::SyncResync
            },
            expected,
            at_eof,
        });
        self.run.events.push(Event::Error { diag: DIAG_SYNTAX });
        let offending = self.feed.get(self.pos).map(|(kind, _)| *kind);
        match offending {
            Some(kind) if !sync.contains(&kind) => {
                // Consume: progress guarantee for iteration contexts.
                self.run.events.push(Event::Start {
                    kind: ERROR_KIND,
                    forward_parent: None,
                });
                self.bump();
                self.run.events.push(Event::Finish);
            }
            _ => {
                // EOF or sync-protected: the missing mandatory item
                // becomes a missing marker with an empty span at
                // `prev_token_end` ([`Engine::last_end`]). The marker is
                // zero-width, so it owns no trivia — the gap to the
                // protected closer (or to EOF) stays open for the next
                // real `bump`'s [`Engine::fill_trivia`] — and the
                // enclosing `Rep` still breaks on the zero-progress
                // iteration. A declared candidate materializes as its
                // own kind (the §5.4 row 2 declared list wins over the
                // opaque sentinel).
                let at = self.last_end;
                let kind = declared.unwrap_or(MISSING_KIND);
                self.run.events.push(Event::Token { kind, n_raw: 1 });
                self.run.tokens.push((kind, at..at));
            }
        }
        *depth_budget = depth_budget.saturating_sub(1);
    }

    /// Recovery step for [`Pat::Recover`] (document-level skip): emit an
    /// error + ERROR node around the offending token and consume it.
    /// Silent no-op at EOF — there is nothing left to recover, and the
    /// enclosing `Rep` breaks on the zero-progress iteration instead of
    /// manufacturing an empty error. The §7.5 site records the
    /// step-skip provenance and whatever expectation was live when the
    /// alternatives ran out.
    ///
    /// Auto-cold like [`Engine::recover`] (§5.4 row 5's default column).
    #[cold]
    fn recover_step(&mut self) {
        if self.feed.get(self.pos).is_none() {
            return;
        }
        let at_eof = self.feed.get(self.pos + 1).is_none();
        let expected = self.expected_here;
        self.run.errors += 1;
        self.run.error_sites.push(ErrorSite {
            severity: Severity::Error,
            provenance: RepairProvenance::RecoverStep,
            expected,
            at_eof,
        });
        self.run.events.push(Event::Error { diag: DIAG_SYNTAX });
        self.run.events.push(Event::Start {
            kind: ERROR_KIND,
            forward_parent: None,
        });
        self.bump();
        self.run.events.push(Event::Finish);
    }

    /// Interpret a pattern; `true` on match (committed), `false` on
    /// mismatch (rolled back). `sync` governs recovery consumption.
    ///
    /// Commit discipline (the losslessness guarantee): `Seq` keeps its
    /// committed prefix on failure (consumed tokens are never dropped at
    /// a rule boundary); `Alt`/`Opt`/`Rep` roll back failed attempts —
    /// alternatives whose first item can partially match must therefore
    /// be prefix-disjoint (generated grammars dispatch with [`Pat::Peek`]).
    fn pat(&mut self, pat: &Pat, sync: &[u16]) -> bool {
        match pat {
            Pat::Tok(kind) => {
                if self.feed.get(self.pos).is_some_and(|(k, _)| k == kind) {
                    self.bump()
                } else {
                    // §7.5: the mismatch-point expectation.
                    self.expected_here = TokenSet::single(*kind);
                    false
                }
            }
            Pat::Seq(items) => {
                // PGO superinstruction fast path (§10.2): a hot leading
                // token-shift run executes as ONE fused dispatch. The
                // fused loop bumps through the same consume path per
                // token and keeps the committed-prefix discipline on a
                // mid-run mismatch, so the output is the generic run's,
                // byte for byte (tests/superinstr.rs).
                let fused = self.supers.map_or(0, |set| hot_run_len(set, items));
                let all_matched = if fused > 0 {
                    self.token_run(&items[..fused])
                        && items[fused..].iter().all(|item| self.pat(item, sync))
                } else {
                    items.iter().all(|item| self.pat(item, sync))
                };
                // Keep the committed prefix even on failure: the rule
                // boundary turns it into the recovery region.
                all_matched
            }
            Pat::Alt(alternatives) => {
                // The Alt-level expectation is the union of the failed
                // attempts' deepest expectations — "one of these".
                let mut union = TokenSet::EMPTY;
                for alternative in alternatives {
                    let mark = self.mark();
                    if self.pat(alternative, sync) {
                        return true;
                    }
                    union.union(&self.expected_here);
                    self.reset(mark);
                }
                self.expected_here = union;
                false
            }
            Pat::Opt(inner) => {
                let mark = self.mark();
                if !self.pat(inner, sync) {
                    self.reset(mark);
                }
                true
            }
            Pat::Rep(inner) => {
                loop {
                    let mark = self.mark();
                    if !self.pat(inner, sync) {
                        self.reset(mark);
                        break;
                    }
                    // Zero-progress iteration (e.g. a recovery that could
                    // not consume): break instead of spinning.
                    if self.pos == mark.0 {
                        break;
                    }
                }
                true
            }
            Pat::Node(kind, inner) => {
                let mark = self.mark();
                self.run.events.push(Event::Start {
                    kind: *kind,
                    forward_parent: None,
                });
                if self.pat(inner, sync) {
                    self.run.events.push(Event::Finish);
                    true
                } else {
                    self.reset(mark);
                    false
                }
            }
            Pat::Rule(id) => self.rule(*id),
            Pat::Expr(id) => self.pratt_climb(self.desc.expr(*id), 0),
            Pat::Peek { tok, pat } => {
                if self.feed.get(self.pos).is_some_and(|(k, _)| k == tok) {
                    self.pat(pat, sync)
                } else {
                    self.expected_here = TokenSet::single(*tok);
                    false
                }
            }
            Pat::PeekSet { toks, pat } => {
                if self
                    .feed
                    .get(self.pos)
                    .is_some_and(|(k, _)| toks.contains(k))
                {
                    self.pat(pat, sync)
                } else {
                    let mut set = TokenSet::EMPTY;
                    for tok in toks {
                        set.insert(*tok);
                    }
                    self.expected_here = set;
                    false
                }
            }
            Pat::Recover => {
                self.recover_step();
                true
            }
        }
    }

    /// Interpret rule `id`: open its node (+ mode hook), match its body,
    /// recover inside the node on failure — the rule always closes and
    /// the committed token prefix is kept (losslessness).
    fn rule(&mut self, id: u16) -> bool {
        let rule = self.desc.rule(id);
        let kind = rule.node_kind;
        let hook = rule.mode_hook;
        let sync = &rule.sync;
        let insert = &rule.insert;
        let body = &rule.body;
        if let Some(mode) = hook {
            self.run.modes.push(ModeCrossing {
                mode,
                enter: true,
                at: self.pos,
            });
        }
        self.run.events.push(Event::Start {
            kind,
            forward_parent: None,
        });
        let start_pos = self.pos;
        let start_events = self.run.events.len();
        let mut budget: u32 = 8;
        if !self.pat(body, sync) {
            // Recover only when the rule got somewhere: consumed a token
            // or emitted content beyond its own Start. A zero-progress
            // failure (e.g. the trailing Rep iteration at EOF) closes the
            // empty node silently — nothing to recover from.
            if self.pos != start_pos || self.run.events.len() > start_events + 1 {
                self.recover(sync, insert, &mut budget);
            }
        }
        self.run.events.push(Event::Finish);
        if let Some(mode) = hook {
            self.run.modes.push(ModeCrossing {
                mode,
                enter: false,
                at: self.pos,
            });
        }
        true
    }

    /// Pratt precedence climbing (issue 023): `min_bp` is the minimum
    /// binding power to keep climbing; returns `false` when no atom
    /// matched (rolled back — the caller falls through alternatives).
    fn pratt_climb(&mut self, table: &crate::desc::PrattDesc, min_bp: u8) -> bool {
        let mark = self.mark();
        // The precede point: every op node applied at this level inserts
        // its Start HERE, nesting outward around the current subtree
        // (left-assoc chains become right-nested event Starts with
        // correctly interleaved Finishes).
        let sub_start = self.run.events.len();

        if let Some((open, close)) = table.group {
            if self.feed.get(self.pos).is_some_and(|(k, _)| *k == open) {
                self.bump();
                if !self.pratt_climb(table, 0) {
                    self.reset(mark);
                    return false;
                }
                if !self.pat(&Pat::Tok(close), &[]) {
                    // Unterminated group: error region inside the group.
                    let mut budget: u32 = 4;
                    self.recover(&[], &[], &mut budget);
                }
            } else if !self.climb_primary(table) {
                self.reset(mark);
                return false;
            }
        } else if !self.climb_primary(table) {
            self.reset(mark);
            return false;
        }

        // Climb: infix binaries and postfix unaries while binding power
        // holds. Each application inserts its node Start at `sub_start`
        // (wrapping the current subtree), bumps the operator, parses the
        // rhs (infix) and closes its own node.
        while let Some((kind, _)) = self.feed.get(self.pos) {
            let kind = *kind;
            if let Some(infix) = table
                .infix
                .iter()
                .find(|i| i.token == kind && i.lbp >= min_bp)
                .copied()
            {
                self.run.events.insert(
                    sub_start,
                    Event::Start {
                        kind: infix.node,
                        forward_parent: None,
                    },
                );
                self.bump();
                if !self.pratt_climb(table, infix.rbp) {
                    // Dangling operator: error region inside the node.
                    let mut budget: u32 = 4;
                    self.recover(&[], &[], &mut budget);
                }
                self.run.events.push(Event::Finish);
            } else if let Some(postfix) = table
                .postfix
                .iter()
                .find(|p| p.token == kind && p.bp >= min_bp)
                .copied()
            {
                self.run.events.insert(
                    sub_start,
                    Event::Start {
                        kind: postfix.node,
                        forward_parent: None,
                    },
                );
                self.bump();
                self.run.events.push(Event::Finish);
            } else {
                break;
            }
        }
        true
    }

    /// The climb primary: dispatch between a prefix mix-in and the bare
    /// atom. A prefix node closes as soon as its operand climb returns —
    /// same-level operators then wrap it via the caller's precede insert
    /// (so `-a + b` is ADD[NEG[a], +, b], never `-a` swallowing `+ b`).
    fn climb_primary(&mut self, table: &crate::desc::PrattDesc) -> bool {
        if let Some(unary) = table
            .prefix
            .iter()
            .find(|u| self.feed.get(self.pos).is_some_and(|(k, _)| *k == u.token))
            .copied()
        {
            self.run.events.push(Event::Start {
                kind: unary.node,
                forward_parent: None,
            });
            self.bump();
            if !self.pratt_climb(table, unary.bp) {
                return false;
            }
            self.run.events.push(Event::Finish);
            true
        } else {
            self.pat(&table.atom, &[])
        }
    }
}

/// The length of the leading all-`Pat::Tok` run of `items` whose adjacent
/// pairs are hot in `set` — the fused fast path's trigger (0 = no fusion:
/// run shorter than a pair, a non-`Tok` item in the lead, or a cold pair).
/// Longer runs compose from mined pairs — no second mining pass.
#[inline]
fn hot_run_len(set: &SuperSet, items: &[Pat]) -> usize {
    let mut previous: Option<u16> = None;
    let mut run = 0_usize;
    for item in items {
        let Pat::Tok(kind) = item else {
            break;
        };
        if let Some(previous_kind) = previous {
            if !set.is_hot_pair(previous_kind, *kind) {
                break;
            }
        }
        previous = Some(*kind);
        run += 1;
    }
    if run >= 2 { run } else { 0 }
}
