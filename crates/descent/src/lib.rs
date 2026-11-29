//! # descent — descriptor-driven descent + Pratt backend (issue 023, §7.4)
//!
//! A hand-written descent **engine** whose control flow is data: grammars
//! are [`desc::Desc`]riptors (sequences, alternatives, repetition, node
//! wrapping) interpreted over a token feed, emitting the runtime-core
//! 8-byte event protocol. Expressions use the **Pratt** backend
//! (`pratt::PrattDesc`): binding powers + associativity encoded as
//! `(left, right)` pairs, prefix/postfix unary mix-ins.
//!
//! ## Contract (mirrors the packs-json reference, issue 019)
//!
//! - **Events**: [`Event::Start`]/[`Event::Finish`] bracket nodes,
//!   [`Event::Token`] leaves (`n_raw == 1`). Whitespace is *never* a token
//!   event (ADR-008) — it flows through trivia records.
//! - **Ranges**: clean `(kind, range)` pairs parallel to token events,
//!   DFS order; trivia records cover every gap so ranges + trivia
//!   partition `[0, len)`.
//! - **Errors**: [`Event::Error`] + an `ERROR_KIND` node wrapping the
//!   offending token (omitted at EOF). Recovery consumes the offending
//!   token unless it is one of the rule's sync kinds; every error
//!   guarantees forward progress.
//! - **Shape**: no implicit root — callers wrap (see [`green_tree`]).
//!
//! ## Mode monomorphization hooks
//!
//! Every [`desc::RuleDesc`] pins an optional `mode_hook: Option<u16>` —
//! the lexer mode (issue 022 `lexgen::ModeAction`) the rule's region is
//! scanned in. The engine records hook crossings in [`Run::modes`]; the
//! codegen monomorphizes per pinned mode (one specialization per mode
//! instead of runtime dispatch at hot spots).
//!
//! ## PGO superinstructions (§10.2, §12.2)
//!
//! [`superinstr`] mines hot adjacent token-shift pairs from profile
//! corpora (the data-driven synthesis of §1.3 #16) into a
//! [`superinstr::SuperSet`]; [`parse_events_with`] runs the engine with
//! the table so hot token-shift runs execute as one fused dispatch.
//! The fused output is conformance-gated to equal [`parse_events`]'s run
//! byte for byte.
//!
//! ## GLR islands over the feed (§7.4, §12.2)
//!
//! [`island`] is the GLR island executor's descent-engine integration:
//! the executor (`lr-shadow::island` — the arena GSS with fork/merge
//! caps) rides this engine's own feed contract through a
//! [`island::LookMap`], so the descent verdict, the table verdict and the
//! island verdict all answer over ONE token stream. Islands are selected
//! at compile time only (ADR-007): the analyzer's `@allow_ambiguous`
//! marks the regions; the executor runs them at runtime.

pub mod desc;
pub mod engine;
pub mod island;
pub mod superinstr;

use std::ops::Range;
use std::sync::Arc;

use runtime_core::events::{self, Event};
use runtime_core::input::Source;
use runtime_core::sink::{TriviaRecord, drive_sink_with_states, start_states};
use runtime_core::tree::{GreenNode, NodeCache, TreeBuilder};

pub use desc::{Desc, InfixDesc, Pat, PrattDesc, RuleDesc, UnaryDesc};
pub use engine::{ModeCrossing, Run, parse_events, parse_events_with};
pub use island::{LookMap, STRANGER, island_over_feed};
pub use superinstr::{SuperEntry, SuperSet, mine};

/// Wrap a run's events in one implicit root and drive them through the
/// full tree integration (`process` → `drive_sink` → `TreeBuilder`).
/// Mirrors `packs_json::reference::parse` — no implicit root in the raw
/// stream, exactly one root node in the tree.
///
/// # Errors
/// Structural errors (a malformed event stream) propagate as `Err`;
/// syntax errors are recovered, not errors.
pub fn green_tree(
    run: &Run,
    source: &str,
    root_kind: u16,
    trivia_kind: u16,
) -> Result<Arc<GreenNode>, String> {
    green_tree_with_states(run, source, root_kind, trivia_kind, &[])
}

/// [`green_tree`] with the §7.4/ADR-005 parse-state stamps applied:
/// `token_states` (parallel to the run's clean token stream — the
/// per-token pre-shift states `lr_shadow::stamp::shift_states` derives
/// off the shadow automaton) stamp every token-bearing node through the
/// drive ([`start_states`] resolves each node's first-token state; the
/// §7.6 header field the reuse predicates consume). An empty slice is
/// the unstamped plain [`green_tree`] behavior.
///
/// # Errors
/// Structural errors (a malformed event stream) propagate as `Err`;
/// syntax errors are recovered, not errors.
pub fn green_tree_with_states(
    run: &Run,
    source: &str,
    root_kind: u16,
    trivia_kind: u16,
    token_states: &[u32],
) -> Result<Arc<GreenNode>, String> {
    let mut wrapped = Vec::with_capacity(run.events.len() + 2);
    wrapped.push(Event::Start {
        kind: root_kind,
        forward_parent: None,
    });
    wrapped.extend(run.events.iter().copied());
    wrapped.push(Event::Finish);
    let output = events::process(&wrapped)?;
    let input = Source::from_str_unchecked(source);
    // NodeCache is !Sync by design (single-threaded parser core) — the
    // Arc satisfies the builder's shared-ownership signature.
    let cache = Arc::new(NodeCache::new());
    let mut builder = TreeBuilder::with_source(cache, &input);
    let records: Vec<TriviaRecord> = run
        .trivia
        .iter()
        .map(|(range, trailing)| TriviaRecord {
            kind: trivia_kind,
            range: range.clone(),
            trailing: *trailing,
        })
        .collect();
    builder.attach_trivia_records(&records);
    let ranges: Vec<Range<u32>> = run.tokens.iter().map(|(_, r)| r.clone()).collect();
    let stamps = start_states(&output, token_states);
    drive_sink_with_states(&output, &ranges, &stamps, &mut builder)?;
    builder.finish()
}

/// Validate a run's stream invariants the way consumers will: balanced
/// enter/exit and single-root shape after wrapping, plus full trivia
/// coverage of `[0, len)`.
#[must_use]
pub fn stream_is_balanced(run: &Run, source: &str, root_kind: u16) -> bool {
    let mut wrapped = Vec::with_capacity(run.events.len() + 2);
    wrapped.push(Event::Start {
        kind: root_kind,
        forward_parent: None,
    });
    wrapped.extend(run.events.iter().copied());
    wrapped.push(Event::Finish);
    if events::process(&wrapped).is_err() {
        return false;
    }
    // Trivia + token ranges must partition [0, len): merge and check gaps.
    let mut spans: Vec<Range<u32>> = run
        .tokens
        .iter()
        .map(|(_, r)| r.clone())
        .chain(run.trivia.iter().map(|(r, _)| r.clone()))
        .collect();
    spans.sort_by_key(|r| r.start);
    let mut cursor = 0_u32;
    for span in spans {
        if span.start != cursor {
            return false;
        }
        cursor = cursor.max(span.end);
    }
    cursor == u32::try_from(source.len()).unwrap_or(u32::MAX)
}
