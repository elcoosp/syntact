//! The conflict-fix suggestions: §6.2's conflict-report artifact and
//! §9.2's diagnostics block.
//!
//! Plan lines pinned — §6.2: *"conflict report:    1 shift/reduce in
//! `old_ternary`, suggested fix: @pratt(right, 4)"* — and §9.2's
//! good-diagnostics block: *"suggestion: right-associativity is standard
//! here — @pratt { assoc = right } (most languages) or wrap the
//! consequent …"*. The report already carried the two contending
//! derivations; the suggested fix is the artifact's second half.
//!
//! The classifier is a pure, deterministic function of the ambiguity
//! mark (ADR-013: identical marks render identically):
//!
//! - an accepted GLR island candidate (`@allow-ambiguous`) needs no fix;
//! - a shift/reduce contention gets the §9.2 precedence block —
//!   right-associativity first, the grouping wrap as the alternative;
//! - a reduce/reduce contention gets the factoring path, with the
//!   island annotation as the accepted-ambiguity route (ADR-007).

use std::fmt;

use crate::report::Ambiguity;

/// The suggested fix for one ambiguity mark.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Suggestion {
    /// §9.2's precedence fix for a shift/reduce contention: right
    /// associativity via `@pratt`, with the grouping wrap as the
    /// alternative reading.
    PrattRight,
    /// The reduce/reduce path: factor the contending productions'
    /// shared prefix, or accept the region as a GLR island (ADR-007).
    Factor,
    /// The region is already an accepted island candidate — no fix
    /// required.
    Island,
}

/// Classify one ambiguity mark into its suggested fix. Deterministic:
/// the same mark always classifies the same way.
#[must_use]
pub fn classify(ambiguity: &Ambiguity) -> Suggestion {
    if ambiguity.allowed {
        Suggestion::Island
    } else {
        match ambiguity.kind {
            lr_shadow::ConflictKind::ShiftReduce => Suggestion::PrattRight,
            lr_shadow::ConflictKind::ReduceReduce => Suggestion::Factor,
        }
    }
}

impl fmt::Display for Suggestion {
    /// The unindented fix block (§9.2's shape). The report indents each
    /// line two spaces under its ambiguity.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::PrattRight => {
                writeln!(f, "suggestion: right-associativity is standard here —")?;
                writeln!(f, "  @pratt {{ assoc = right }}   (most languages)")?;
                write!(
                    f,
                    "or wrap the contending region in a grouping rule   \
                     (if the other reading is intended)"
                )
            }
            Self::Factor => {
                writeln!(
                    f,
                    "suggestion: factor the contending productions' shared prefix, \
                     or accept the region as a GLR island (ADR-007) —"
                )?;
                write!(f, "  allow-ambiguous=\"true\"")
            }
            Self::Island => write!(f, "suggestion: island candidate accepted — no fix required"),
        }
    }
}

/// The indented suggestion lines the determinism report renders under
/// one ambiguity block (two spaces, matching the `interp #N:` lines).
#[must_use]
pub fn lines(ambiguity: &Ambiguity) -> Vec<String> {
    let block = classify(ambiguity).to_string();
    block.lines().map(|line| format!("  {line}")).collect()
}
