//! The fuzz invariant harness (roadmap §9.1 row 8, §11.1.5 a–e).
//!
//! Plan line pinned (§9.1): *"`syntact fuzz mylang.gir` — safety +
//! incremental-equivalence + recovery invariants"*. The harness runs
//! the §11.1.5 invariants **deterministically** over mutated seed
//! documents through any registered pack — std-only, fixed-seed
//! xorshift, no nightly cargo-fuzz dependency, runnable under `cargo
//! test --workspace`:
//!
//! - **lexer determinism** (§11.1.5a): `parse_events(x)` twice —
//!   identical events, token ranges, error count;
//! - **safety / panic-freedom** (§11.1.5b): every parse and lex runs to
//!   completion; a panic is caught, reported as a violation, and the
//!   harness keeps counting;
//! - **incremental equivalence** (§11.1.5c): the mutation is applied as
//!   an [`incremental::Edit`]; the engine's spliced token stream must
//!   equal a full lex of the mutated source (the engine's contract);
//! - **recovery invariants** (§11.1.5d): losslessness
//!   (`render(parse(x)) == x`, error regions included — §7.5.4) and
//!   determinism under repetition (two parses, deep-equal trees);
//! - **query determinism** (§11.1.5e): the mutant's event stream is
//!   matched with one compiled wildcard probe — the pull cursor twice,
//!   the streaming sink once — and the match lists must agree: same
//!   bytes → same query matches through either §7.8 consumer.
//!
//! The grammar-shaped plan line takes documents through the registry
//! (like `conformance`/`bench`): the §11.1.5 invariants gate the
//! shipped packs; generated crates run their own emitted gates.

use std::ops::Range;

use incremental::Engine;
use incremental::engine::ParseLexer;
use pack_registry::PackEntry;
use query::{CompiledQuery, KindResolver, PredicateArg, QueryCursor, QuerySink, compile};
use runtime_core::events::{self, Event};
use runtime_core::input::Source;
use runtime_core::sink::drive_sink;
use serde::{Deserialize, Serialize};

/// One fuzzed input case.
#[derive(Debug, Clone)]
pub struct Doc {
    /// The seed's display name (violations reference it).
    pub name: String,
    /// The seed source (mutations are applied to it).
    pub source: String,
}

/// One invariant violation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Violation {
    /// The violated invariant (`"safety"`, `"losslessness"`,
    /// `"lexer-determinism"`, `"recovery-determinism"`,
    /// `"incremental-equivalence"`, `"query-determinism"`).
    pub invariant: String,
    /// The seed document's name.
    pub seed: String,
    /// The case index (deterministic — reproducible with the seed).
    pub case: u32,
    /// What happened (op + detail, no source echo — mutants can be
    /// regenerated from the seed + case).
    pub detail: String,
}

/// The harness report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FuzzReport {
    /// The pack the harness drove.
    pub pack: String,
    /// The RNG seed (same seed → same mutants → same report).
    pub seed: u64,
    /// Requested case count.
    pub cases: u32,
    /// Seed documents.
    pub docs: usize,
    /// Mutants actually generated (one per case; a case whose op could
    /// not be placed is skipped and not counted).
    pub mutants: u32,
    /// Checks run per invariant, in fixed order.
    pub checks: Vec<(String, usize)>,
    /// Every violation found, in case order.
    pub violations: Vec<Violation>,
}

/// Fixed-seed xorshift64* — deterministic across platforms and runs
/// (no external RNG dependency; §10.2's machine-independent posture).
struct Rng(u64);

impl Rng {
    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// Uniform index into `0..bound` (`bound > 0`).
    fn below(&mut self, bound: usize) -> usize {
        usize::try_from(self.next_u64() % (bound as u64)).unwrap_or(0)
    }
}

/// The mutation operators (§11.1.5's "mutated real files + curated
/// cases"): delete, insert, duplicate, and substitute — each described
/// twice, as the [`incremental::Edit`] the engine splices and as the
/// byte mutation the fresh lex compares against.
enum Op {
    Delete,
    Insert,
    Duplicate,
    Substitute,
}

const OP_CHOICES: [Op; 4] = [Op::Delete, Op::Insert, Op::Duplicate, Op::Substitute];

const INSERTS: [&str; 8] = ["\"", "{", "}", "[", "]", ",", ":", "1"];

/// Apply `op` at a char-boundary position of `source`. Returns the
/// mutated text and the equivalent [`incremental::Edit`], or `None`
/// when the op has no place (empty source, boundary at EOF for
/// delete/duplicate).
fn mutate(source: &str, op: &Op, rng: &mut Rng) -> Option<(String, incremental::Edit)> {
    // Positions are char boundaries (byte offsets from char_indices).
    let boundaries: Vec<usize> = source.char_indices().map(|(i, _)| i).collect();
    let position = if boundaries.is_empty() {
        0
    } else {
        boundaries[rng.below(boundaries.len())]
    };
    let tail = &source[position..];
    match op {
        Op::Delete => {
            // Delete one char (1..=4 bytes) — needs a char to delete.
            let len = tail.chars().next()?.len_utf8();
            Some((
                format!("{}{}", &source[..position], &source[position + len..]),
                incremental::Edit::delete(position, position + len),
            ))
        }
        Op::Insert => {
            let text = INSERTS[rng.below(INSERTS.len())];
            Some((
                format!("{}{text}{}", &source[..position], tail),
                incremental::Edit::insert(position, text),
            ))
        }
        Op::Duplicate => {
            // Duplicate a short run of chars (bounded by the tail).
            let run: String = tail.chars().take(3).collect();
            if run.is_empty() {
                return None;
            }
            Some((
                format!("{}{run}{}", &source[..position], tail),
                incremental::Edit::insert(position + run.len(), run),
            ))
        }
        Op::Substitute => {
            // Replace one char with an inserted token (delete+insert in
            // one Edit).
            let len = tail.chars().next()?.len_utf8();
            let text = INSERTS[rng.below(INSERTS.len())];
            Some((
                format!("{}{text}{}", &source[..position], &source[position + len..]),
                incremental::Edit::replace(position, position + len, text),
            ))
        }
    }
}

/// The §11.1.5e probe pattern: a wildcard-root pattern with one
/// capture — every node matches, so the probe exercises matching,
/// capture binding, dedup, and span computation on every mutant
/// stream, pack-agnostically (no kind names to resolve).
const QUERY_PROBE: &str = "( _ @n )";

/// A synthetic wrapper root for the probe stream: `parse_events` emits
/// the pack's own nodes without a stream-level root, and the §7.8
/// consumers expect the wrapped shape the bench drives. Wildcards
/// match every kind, so the exact value only has to stay constant.
const QUERY_STREAM_ROOT: u16 = u16::MAX - 3;

/// The probe's kind resolver: the wildcard pattern resolves no kind
/// names, so a resolver that resolves nothing is the pack-agnostic
/// seam (the same shape the query sink's parity suite drives).
struct NoKinds;

impl KindResolver for NoKinds {
    fn resolve(&self, _name: &str) -> Option<u16> {
        None
    }
}

/// Compile the §11.1.5e probe query (once per harness run).
fn probe_query() -> CompiledQuery {
    compile(QUERY_PROBE, &NoKinds).expect("the wildcard probe pattern compiles")
}

/// Why the §11.1.5e probes disagreed (or could not run).
enum ProbeFailure {
    /// The mutant's event stream failed `process` validation — a pack
    /// stream defect, reported under `safety`.
    Stream(String),
    /// Two passes over the same stream disagreed — the
    /// `query-determinism` violation proper.
    Disagree(String),
}

/// Run the §11.1.5e probes over one mutant's stream: the pull cursor
/// twice plus the streaming sink once, all over the same compiled
/// wildcard probe. `Err` names the first disagreement (or the stream
/// defect that prevented matching).
fn query_determinism_probes(
    compiled: &CompiledQuery,
    source: &str,
    events: Vec<Event>,
    token_ranges: &[(u16, Range<u32>)],
) -> Result<(), ProbeFailure> {
    let mut wrapped = Vec::with_capacity(events.len() + 2);
    wrapped.push(Event::Start {
        kind: QUERY_STREAM_ROOT,
        forward_parent: None,
    });
    wrapped.extend(events);
    wrapped.push(Event::Finish);
    let output = events::process(&wrapped).map_err(ProbeFailure::Stream)?;

    // Pull-cursor pass 1 vs pass 2: same stream, fresh cursor — the
    // dedup state is per-cursor, so reuse would hide a leak.
    let mut scratch = Vec::new();
    let first = {
        let mut predicate = |_: &str, _: &[PredicateArg<'_>]| true;
        let mut cursor = QueryCursor::new(compiled);
        cursor.matches(&output, token_ranges, source, &mut scratch, &mut predicate)
    };
    let second = {
        let mut predicate = |_: &str, _: &[PredicateArg<'_>]| true;
        let mut cursor = QueryCursor::new(compiled);
        cursor.matches(&output, token_ranges, source, &mut scratch, &mut predicate)
    };
    if first != second {
        return Err(ProbeFailure::Disagree(format!(
            "two cursor passes disagree ({} vs {} matches)",
            first.len(),
            second.len()
        )));
    }

    // Streaming-sink pass: the §7.2 push consumer must yield the same
    // match list the pull cursor does (the shared-internals parity
    // contract, widened to every pack's mutant streams).
    let plain_ranges: Vec<Range<u32>> = token_ranges
        .iter()
        .map(|(_, range)| range.clone())
        .collect();
    let mut predicate = |_: &str, _: &[PredicateArg<'_>]| true;
    let mut sink = QuerySink::new(compiled, source, token_ranges, &mut predicate);
    drive_sink(&output, &plain_ranges, &mut sink).map_err(ProbeFailure::Stream)?;
    if sink.matches() != first {
        return Err(ProbeFailure::Disagree(format!(
            "streaming sink disagrees with the pull cursor ({} vs {} matches)",
            sink.matches().len(),
            first.len()
        )));
    }
    Ok(())
}

/// Run the harness: `cases` mutants over the seed documents, all six
/// invariant families per mutant, deterministic in
/// `(pack, docs, cases, seed)`.
#[must_use]
pub fn run(entry: &PackEntry, docs: &[Doc], cases: u32, seed: u64) -> FuzzReport {
    // Silence panic output while the harness unwinds synthetic pack
    // bugs (the original hook is restored before returning).
    let previous_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let report = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        run_inner(entry, docs, cases, seed)
    }));
    std::panic::set_hook(previous_hook);
    // run_inner itself must never unwind; if the AssertUnwindSafe guard
    // fires on a pack panic *inside run_inner's own accounting*, the
    // case loop already caught it — reaching here means the harness
    // itself panicked, which is a bug, not a violation.
    report.expect("harness must not unwind: case panics are caught per case")
}

fn run_inner(entry: &PackEntry, docs: &[Doc], cases: u32, seed: u64) -> FuzzReport {
    let mut rng = Rng(seed ^ 0x9E37_79B9_7F4A_7C15);
    let mut lexer_determinism = 0usize;
    let mut safety = 0usize;
    let mut incremental_equivalence = 0usize;
    let mut losslessness = 0usize;
    let mut recovery_determinism = 0usize;
    let mut query_determinism = 0usize;
    let probe = probe_query();
    let mut violations = Vec::new();
    let mut mutants = 0u32;
    if docs.is_empty() {
        return FuzzReport {
            pack: entry.name.to_string(),
            seed,
            cases,
            docs: 0,
            mutants: 0,
            checks: vec![
                ("lexer-determinism".to_string(), 0),
                ("safety".to_string(), 0),
                ("incremental-equivalence".to_string(), 0),
                ("losslessness".to_string(), 0),
                ("recovery-determinism".to_string(), 0),
                ("query-determinism".to_string(), 0),
            ],
            violations,
        };
    }

    for case in 0..cases.max(1) {
        let doc = &docs[rng.below(docs.len())];
        let op = &OP_CHOICES[rng.below(OP_CHOICES.len())];
        let Some((mutant, edit)) = mutate(&doc.source, op, &mut rng) else {
            continue;
        };
        mutants += 1;

        // Safety (§11.1.5b): every check runs inside catch_unwind so a
        // synthetic pack bug is a counted violation, not a crash.
        let safe_parse =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| (entry.parse)(&mutant)));
        let Ok(tree) = safe_parse else {
            violations.push(Violation {
                invariant: "safety".to_string(),
                seed: doc.name.clone(),
                case,
                detail: "parse panicked".to_string(),
            });
            continue;
        };
        let safe_lex = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            (entry.parse_events)(&mutant)
        }));
        let Ok((events, token_ranges, error_count)) = safe_lex else {
            violations.push(Violation {
                invariant: "safety".to_string(),
                seed: doc.name.clone(),
                case,
                detail: "parse_events panicked".to_string(),
            });
            continue;
        };
        safety += 1;

        // Losslessness (§11.1.5d, §7.5.4): render(parse(x)) == x with
        // error regions included.
        let lossless = tree.as_ref().is_ok_and(|tree| {
            let input = Source::from_str_unchecked(&mutant);
            tree.render(&input) == mutant
        });
        losslessness += 1;
        if !lossless {
            violations.push(Violation {
                invariant: "losslessness".to_string(),
                seed: doc.name.clone(),
                case,
                detail: format!(
                    "render(parse(x)) != x ({} B mutant, parse {:?})",
                    mutant.len(),
                    tree.as_ref().err()
                ),
            });
        }

        // Lexer determinism (§11.1.5a): same bytes → same events,
        // token ranges, and error count.
        let (events2, token_ranges2, error_count2) = (entry.parse_events)(&mutant);
        lexer_determinism += 1;
        if events != events2 || token_ranges != token_ranges2 || error_count != error_count2 {
            violations.push(Violation {
                invariant: "lexer-determinism".to_string(),
                seed: doc.name.clone(),
                case,
                detail: "two lexes of the same bytes disagree".to_string(),
            });
        }

        // Recovery determinism (§11.1.5d): two parses — deep-equal
        // trees (error nodes and trivia included).
        let tree2 = (entry.parse)(&mutant);
        recovery_determinism += 1;
        if tree != tree2 {
            violations.push(Violation {
                invariant: "recovery-determinism".to_string(),
                seed: doc.name.clone(),
                case,
                detail: "two parses disagree (deep tree inequality)".to_string(),
            });
        }

        // Incremental equivalence (§11.1.5c): the mutation is applied
        // as an Edit on the SEED; the engine's spliced stream over the
        // seed's own token stream must equal a full lex of the mutated
        // source (the engine's contract).
        let seed_tokens = (entry.parse_events)(&doc.source).1;
        let lexer = ParseLexer {
            parse: move |source: &str| (entry.parse_events)(source).1,
        };
        let engine = Engine { lexer: &lexer };
        let outcome = engine.incremental_edit(&doc.source, &seed_tokens, edit);
        let fresh = (entry.parse_events)(&mutant).1;
        incremental_equivalence += 1;
        if outcome.tokens != fresh {
            violations.push(Violation {
                invariant: "incremental-equivalence".to_string(),
                seed: doc.name.clone(),
                case,
                detail: format!(
                    "engine splice != fresh lex ({} vs {} tokens, rejection {:?})",
                    outcome.tokens.len(),
                    fresh.len(),
                    outcome.rejection
                ),
            });
        }

        // Query determinism (§11.1.5e): the mutant's stream matched by
        // the pull cursor twice and the streaming sink once — same
        // bytes → same query matches through either §7.8 consumer. A
        // probe panic is a safety-class defect (the harness discipline:
        // caught, counted, not fatal).
        let query_outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            query_determinism_probes(&probe, &mutant, events, &token_ranges)
        }));
        match query_outcome {
            Err(_) => {
                violations.push(Violation {
                    invariant: "safety".to_string(),
                    seed: doc.name.clone(),
                    case,
                    detail: "query probe panicked".to_string(),
                });
                continue;
            }
            Ok(Err(ProbeFailure::Stream(detail))) => {
                violations.push(Violation {
                    invariant: "safety".to_string(),
                    seed: doc.name.clone(),
                    case,
                    detail,
                });
            }
            Ok(Err(ProbeFailure::Disagree(detail))) => {
                violations.push(Violation {
                    invariant: "query-determinism".to_string(),
                    seed: doc.name.clone(),
                    case,
                    detail,
                });
            }
            Ok(Ok(())) => {}
        }
        query_determinism += 1;
    }

    FuzzReport {
        pack: entry.name.to_string(),
        seed,
        cases,
        docs: docs.len(),
        mutants,
        checks: vec![
            ("lexer-determinism".to_string(), lexer_determinism),
            ("safety".to_string(), safety),
            (
                "incremental-equivalence".to_string(),
                incremental_equivalence,
            ),
            ("losslessness".to_string(), losslessness),
            ("recovery-determinism".to_string(), recovery_determinism),
            ("query-determinism".to_string(), query_determinism),
        ],
        violations,
    }
}

/// Render the human-readable report.
#[must_use]
pub fn render_text(report: &FuzzReport) -> String {
    use std::fmt::Write as _;
    let mut out = String::new();
    let _ = writeln!(
        out,
        "fuzz pack `{}`: {} case(s) over {} seed doc(s), seed {} — {} mutant(s)",
        report.pack, report.cases, report.docs, report.seed, report.mutants
    );
    for (invariant, count) in &report.checks {
        let _ = writeln!(out, "  {invariant}: {count} check(s)");
    }
    if report.violations.is_empty() {
        let _ = writeln!(out, "no violations");
    } else {
        for violation in &report.violations {
            let _ = writeln!(
                out,
                "  VIOLATION {} seed `{}` case {}: {}",
                violation.invariant, violation.seed, violation.case, violation.detail
            );
        }
        let _ = writeln!(out, "{} violation(s)", report.violations.len());
    }
    out
}

/// Render the machine-readable report (serde struct order, two-space
/// pretty indent, trailing newline — the trace/pgo/bench convention).
#[must_use]
pub fn render_json(report: &FuzzReport) -> String {
    let mut out = serde_json::to_string_pretty(report).unwrap_or_else(|_| "{}".to_string());
    out.push('\n');
    out
}
