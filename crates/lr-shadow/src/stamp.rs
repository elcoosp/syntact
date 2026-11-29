//! The parse-state stamp derivation (roadmap §7.4 "Parse states ride
//! along", ADR-005, issue 045's named remaining gap).
//!
//! The shadow automaton is the only component that knows which LR(1)
//! state the machine occupies at every point of a parse. [`shift_states`]
//! replays the resolved `action`/`goto` tables over a token stream and
//! records the **pre-shift state** per token — the state the machine sat
//! in when that token was shifted. Tree-sitter stores exactly this
//! per-node (`subtree.h:110-153`), and its reuse engine matches against
//! it (`parser.c:470-503`); §7.7's reuse predicate list consumes it the
//! same way. The walk is a pure function of `(automaton, tokens)` —
//! deterministic, total (rejections mirror the driver's
//! [`StepError`]) — and it runs OFF the descent hot path: the descent
//! engine keeps its zero-table-dispatch happy path (§7.4's own
//! rationale); consumers stamp once per document, like superinstruction
//! mining.

use crate::automaton::{Action, Automaton, StateId};
use crate::driver::StepError;
use crate::lower::Look;

/// Derive the per-token pre-shift states for `tokens` (a scanner feed
/// mapped into the automaton's [`Look`] alphabet, pseudo-EOF excluded —
/// the machine appends it itself, exactly like [`crate::driver::parse`]).
///
/// The result is parallel to `tokens`: entry `i` is the state the
/// machine occupied immediately before shifting token `i`. On
/// acceptance the vector's length equals `tokens.len()` and its length
/// equals the driver's shift count. On rejection the [`StepError`] is
/// byte-identical to [`crate::driver::parse`]'s for the same input
/// (same state, same offending index, same expected set) — the
/// derivation is the driver's walk with a recorder attached.
///
/// Deterministic and total: the same `(automaton, tokens)` pair always
/// yields the same result, and the same step budget guards ε-cyclic
/// tables ([`crate::driver::parse`]'s posture — a budgeted stop is a
/// rejection, never a hang).
///
/// # Errors
/// The first terminal with no action (or a malformed table): the same
/// [`StepError`] the table driver reports for the same input.
pub fn shift_states(automaton: &Automaton, tokens: &[Look]) -> Result<Vec<u32>, StepError> {
    let feed_len = u64::try_from(tokens.len()).unwrap_or(u64::MAX);
    let states = u64::try_from(automaton.states.len()).unwrap_or(u64::MAX);
    let productions = u64::try_from(automaton.lowered.productions.len()).unwrap_or(u64::MAX);
    // The driver's budget verbatim: every well-formed run shifts at most
    // once per token and interleaves at most states × productions
    // ε-reductions between two shifts.
    let budget = feed_len
        .saturating_mul(states.saturating_add(productions))
        .saturating_add(feed_len)
        .saturating_add(64);

    let mut stack: Vec<StateId> = vec![automaton.start];
    let mut stamps: Vec<u32> = Vec::with_capacity(tokens.len());
    let mut cursor = 0_usize;
    let mut steps = 0_u64;

    loop {
        if steps > budget {
            let state = stack.last().copied().unwrap_or(automaton.start);
            return Err(rejected(automaton, state, cursor));
        }
        steps += 1;

        let Some(&state) = stack.last() else {
            // Unreachable through construction (the start state is never
            // popped), but the walk stays total over hand-built tables.
            return Err(rejected(automaton, automaton.start, cursor));
        };
        let look = tokens.get(cursor).copied().unwrap_or(Look::EOF);
        let Some(action) = automaton.action(state, look).copied() else {
            return Err(rejected(automaton, state, cursor));
        };
        match action {
            Action::Shift(target) => {
                // The stamp: the state the machine sat in when the token
                // was shifted (tree-sitter's per-node parse_state).
                stamps.push(state.0);
                stack.push(target);
                cursor += 1;
            }
            Action::Reduce(prod) => {
                // Reduce actions only ever reference productions of the
                // lowering (the augmented production reduces to Accept).
                let Some(production) = automaton.lowered.productions.get(prod as usize) else {
                    return Err(rejected(automaton, state, cursor));
                };
                let Some(top) = stack.len().checked_sub(production.symbols.len()) else {
                    // A malformed table reducing more states than exist.
                    return Err(rejected(automaton, state, cursor));
                };
                if top == 0 {
                    return Err(rejected(automaton, state, cursor));
                }
                stack.truncate(top);
                let Some(&frame) = stack.last() else {
                    return Err(rejected(automaton, state, cursor));
                };
                let Some(target) = automaton.goto(frame, production.lhs) else {
                    return Err(rejected(automaton, state, cursor));
                };
                stack.push(target);
            }
            Action::Accept => {
                debug_assert_eq!(cursor, tokens.len(), "accept rides the pseudo-EOF");
                return Ok(stamps);
            }
        }
        if cursor > tokens.len() {
            // Defensive: a malformed table shifting on the pseudo-EOF.
            let state = stack.last().copied().unwrap_or(automaton.start);
            return Err(rejected(automaton, state, cursor));
        }
    }
}

/// Build the rejection step error at `state`/`at` (the driver's
/// `rejected`, minus the counters the outcome carries and the stamps do
/// not).
fn rejected(automaton: &Automaton, state: StateId, at: usize) -> StepError {
    StepError {
        state: state.0,
        at,
        expected: automaton.expected(state),
    }
}
