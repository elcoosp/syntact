//! # gir-analysis — FIRST/FOLLOW, LL(1) verdicts, determinism report
//!
//! Issues 010 + 012: fixpoint analysis over the canonical GIR.
//!
//! - [`first_follow`] — FIRST/NULLABLE and FOLLOW fixpoints.
//! - [`ll1`] — per-rule LL(1) verdicts with conflict enumeration.
//! - [`report`] — the determinism report (backend classification:
//!   pratt / descent / table, plus the §6.2 ambiguity marks with island
//!   candidates) consumed by codegen and `syntact check`.
//! - [`heatmap`] — the §6.2 ambiguity heatmap: the report's static
//!   conflict attribution joined with the table driver's conflict
//!   decisions over a corpus profile (per-rule conflict density).
//! - [`suggest`] — the §6.2/§9.2 conflict-fix suggestions: the report's
//!   suggested-fix blocks (pratt/factor/island, deterministic per mark).

pub mod first_follow;
pub mod heatmap;
pub mod ll1;
pub mod report;
pub mod suggest;

pub use first_follow::{FirstSet, FirstSets, FollowSets, LookSet};
pub use heatmap::{AmbiguityHeatmap, ConflictProfile, HeatRow, profile};
pub use ll1::{Conflict, Ll1Verdict, Obstruction};
pub use report::{
    Ambiguity, Backend, ConflictSite, DeterminismReport, DeterminismScore, RuleVerdict,
    left_recursion,
};
pub use suggest::{Suggestion, classify};
