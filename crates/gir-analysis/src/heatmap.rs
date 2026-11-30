//! The ambiguity heatmap (roadmap §6.2, fourth output artifact):
//! per-rule conflict density over corpus profile.
//!
//! Plan line pinned (§6.2): *"ambiguity heatmap:  per-rule conflict
//! density over corpus profile"* — the determinism report's static
//! conflict attribution (sites and ambiguity marks, §6.1 pass 4) joins
//! the dynamic half: the table driver's conflict-state decisions over a
//! corpus profile. [`profile`] runs each corpus document through the
//! shadow automaton's own LR(1) machine ([`lr_shadow::driver`], the
//! backend that parses conflicting grammars — the descent lowering
//! refuses them) and records which conflict-attributed states the
//! machine actually decided in; [`AmbiguityHeatmap`] renders one row
//! per conflict-bearing rule with its decision count and per-token
//! density. Rules the corpus never exercises render `profiled=false` —
//! their ambiguity is latent, not measured.
//!
//! Determinism: every count iterates a `BTreeMap` in rule-id order
//! (ADR-013's stable-emission posture), the machine is total and
//! deterministic ([`lr_shadow::driver::parse_traced`]), and identical
//! inputs render byte-identical reports.

use std::collections::BTreeMap;
use std::fmt;

use gir_ir::{Grammar, RuleId};
use lr_shadow::ambiguity_marks;
use lr_shadow::driver::{StateVisits, parse_traced};
use lr_shadow::lower::Look;

use crate::report::{Backend, DeterminismReport};

/// The dynamic half of the heatmap: how the corpus actually exercised
/// the automaton's conflict regions. Built by [`profile`] over scanner
/// feeds (one `Look` per non-trivia token, the table machine's own
/// alphabet).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConflictProfile {
    /// Corpus documents profiled (one feed per document).
    pub documents: u64,
    /// Documents the table machine accepted end to end.
    pub accepted: u64,
    /// Non-trivia tokens consumed across all documents (the density
    /// denominator).
    pub tokens: u64,
    /// Conflict decisions per attributed rule: how many times the
    /// machine decided at a state an ambiguity mark claims for the
    /// rule. Only rules with marks appear.
    pub decisions: BTreeMap<RuleId, u64>,
}

/// Profile the corpus: run every feed through the table machine and
/// attribute its conflict-state decisions to the ambiguity marks'
/// rules. Deterministic — the same `(automaton, feeds)` pair always
/// yields the same profile.
///
/// When one state hosts several contention marks (two contended
/// terminals in one item set), its decisions attribute to the first
/// mark that recorded the state (marks render in conflict order, so
/// the choice is deterministic); the join never double-counts.
#[must_use]
pub fn profile(automaton: &lr_shadow::Automaton, feeds: &[Vec<Look>]) -> ConflictProfile {
    // State → attributed rule, straight from the marks' recorded
    // contention states (the attribution the report renders).
    let mut state_rule: BTreeMap<u32, RuleId> = BTreeMap::new();
    for mark in ambiguity_marks(automaton) {
        for state in &mark.states {
            state_rule.entry(state.0).or_insert(mark.rule);
        }
    }

    let mut documents = 0_u64;
    let mut accepted = 0_u64;
    let mut tokens = 0_u64;
    let mut decisions: BTreeMap<RuleId, u64> = BTreeMap::new();
    for feed in feeds {
        let mut visits = StateVisits::new();
        let outcome = parse_traced(automaton, feed, &mut visits);
        documents += 1;
        tokens += u64::try_from(feed.len()).unwrap_or(u64::MAX);
        if outcome.accepted {
            accepted += 1;
        }
        for (state, count) in visits.iter() {
            if let Some(rule) = state_rule.get(&state) {
                *decisions.entry(*rule).or_insert(0) += count;
            }
        }
    }
    ConflictProfile {
        documents,
        accepted,
        tokens,
        decisions,
    }
}

/// One heatmap row: a rule the static report or the corpus profile
/// flags, with both halves joined.
#[derive(Debug, Clone, PartialEq)]
pub struct HeatRow {
    /// The rule the row describes.
    pub rule: RuleId,
    /// The rule's grammar name.
    pub name: String,
    /// The backend the report classified the rule as.
    pub backend: Backend,
    /// Static half: LL(1) conflict sites the report attributes to the
    /// rule.
    pub sites: u64,
    /// Static half: ambiguity marks (shadow-automaton contentions)
    /// attributed to the rule.
    pub ambiguities: u64,
    /// Whether any of the rule's marks was accepted as a GLR island
    /// candidate (`@allow-ambiguous`).
    pub allowed: bool,
    /// Dynamic half: conflict decisions the corpus drove through the
    /// rule's marked states.
    pub decisions: u64,
    /// Decisions per token consumed over the corpus (0.0 without a
    /// corpus; renders to three decimals).
    pub density: f64,
    /// Whether the corpus reached the rule's conflict region at all.
    pub profiled: bool,
}

/// The §6.2 ambiguity heatmap: the determinism report's conflict
/// bearing rules, annotated with the corpus profile's decision counts.
/// Rows render in rule-id order (stable emission, ADR-013).
#[derive(Debug, Clone, PartialEq)]
pub struct AmbiguityHeatmap {
    /// One row per conflict-bearing rule, ascending by rule id.
    pub rows: Vec<HeatRow>,
    /// Corpus documents profiled (the profile's totals, echoed).
    pub documents: u64,
    /// Documents the table machine accepted.
    pub accepted: u64,
    /// Non-trivia tokens consumed (the density denominator).
    pub tokens: u64,
    /// Rows the corpus actually exercised (`decisions > 0`).
    pub profiled_rules: usize,
}

impl AmbiguityHeatmap {
    /// Join the static report with the dynamic profile: every rule the
    /// report flags (site or mark) or the corpus exercised becomes a
    /// row; density is decisions per token (0.0 without a corpus).
    #[must_use]
    pub fn compute(
        report: &DeterminismReport,
        grammar: &Grammar,
        corpus: &ConflictProfile,
    ) -> Self {
        let mut sites: BTreeMap<RuleId, u64> = BTreeMap::new();
        for conflict in &report.conflicts {
            *sites.entry(conflict.rule).or_insert(0) += 1;
        }
        let mut marks: BTreeMap<RuleId, u64> = BTreeMap::new();
        let mut allowed: BTreeMap<RuleId, bool> = BTreeMap::new();
        for ambiguity in &report.ambiguities {
            *marks.entry(ambiguity.rule).or_insert(0) += 1;
            allowed
                .entry(ambiguity.rule)
                .and_modify(|seen| *seen |= ambiguity.allowed)
                .or_insert(ambiguity.allowed);
        }

        let rows: Vec<HeatRow> = grammar
            .rules
            .iter()
            .filter_map(|rule| {
                let sites = sites.get(&rule.id).copied().unwrap_or(0);
                let marks = marks.get(&rule.id).copied().unwrap_or(0);
                let decisions = corpus.decisions.get(&rule.id).copied().unwrap_or(0);
                if sites == 0 && marks == 0 && decisions == 0 {
                    return None;
                }
                let density = if corpus.tokens == 0 {
                    0.0
                } else {
                    decisions as f64 / corpus.tokens as f64
                };
                Some(HeatRow {
                    rule: rule.id,
                    name: grammar.rule_name(rule.id).to_owned(),
                    backend: report.backend_for(rule.id),
                    sites,
                    ambiguities: marks,
                    allowed: allowed.get(&rule.id).copied().unwrap_or(false),
                    decisions,
                    density,
                    profiled: decisions > 0,
                })
            })
            .collect();
        let profiled_rules = rows.iter().filter(|row| row.profiled).count();
        Self {
            profiled_rules,
            rows,
            documents: corpus.documents,
            accepted: corpus.accepted,
            tokens: corpus.tokens,
        }
    }

    /// The row for `rule`, when the rule is conflict-bearing.
    #[must_use]
    pub fn row(&self, rule: RuleId) -> Option<&HeatRow> {
        self.rows.iter().find(|row| row.rule == rule)
    }
}

impl fmt::Display for AmbiguityHeatmap {
    /// Deterministic snapshot form (ADR-013): the summary line, then
    /// one line per conflict-bearing rule in rule-id order.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(
            f,
            "heatmap: {} conflict-bearing rule(s), {} exercised by the corpus \
             ({} documents, {} tokens, {} accepted)",
            self.rows.len(),
            self.profiled_rules,
            self.documents,
            self.tokens,
            self.accepted,
        )?;
        for row in &self.rows {
            writeln!(
                f,
                "heatmap rule {} name={} backend={} sites={} ambiguities={} \
                 allowed={} decisions={} density={:.3} profiled={}",
                row.rule.0,
                row.name,
                row.backend,
                row.sites,
                row.ambiguities,
                row.allowed,
                row.decisions,
                row.density,
                row.profiled,
            )?;
        }
        Ok(())
    }
}
