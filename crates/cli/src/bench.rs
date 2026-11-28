//! The bench budget report (roadmap §9.1 row 4, §10.1 budgets, §10.2
//! baseline artifacts).
//!
//! Plan line pinned (§9.1): *"`syntact bench mylang.gir` — criterion
//! suites + budget report vs tree-sitter baseline"*. The **budget
//! report** half lands here as a CLI artifact over the registered packs:
//! the §10.1 budget table is per-pack numbers (its full-parse row names
//! JSON), and the criterion suites stay `cargo bench -p bench` — this
//! module is the `--save-baseline` report artifact §10.2 names.
//!
//! Two §10.1 rows are measurable through the pack-registry seam:
//!
//! - **full parse** — `(descent, full) ≤ 6 ns/B on JSON` (§10.1 row 3),
//!   measured as the median of `iters` timed `PackEntry::parse` runs;
//! - **tree build** — `≤ 4 ns/node amortized` (§10.1 row 5), measured
//!   as the median of timed `events::process → drive_sink →
//!   TreeBuilder::finish` builds over the pack's own event stream
//!   (synthetic root, trivia excluded — the trivia records are a
//!   pack-private output, so the row is a lower bound by construction).
//!
//! The lexing row (`≤ 2.5 ns/B`) is not isolatable through the registry
//! (`parse_events` folds lexing into event construction), so it stays
//! with the bench crate's phase attribution — a named gap, not a
//! silently wrong number.
//!
//! Budgets are **gated only in release builds**: the §10.1 numbers are
//! x86-64 release budgets, so a debug `syntact bench` reports every row
//! with `pass: null` instead of failing on host speed. The
//! [`evaluate`] seam takes the budget table explicitly so tests can pin
//! pass/fail with synthetic limits, machine-independent.

use std::fmt::Write as _;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use pack_registry::PackEntry;
use runtime_core::input::Source;
use runtime_core::sink::drive_sink;
use runtime_core::tree::{NodeCache, TreeBuilder};
use serde::{Deserialize, Serialize};

/// The baseline artifact file name inside `--save-baseline <DIR>`.
const BASELINE_FILE: &str = "bench-report.json";

/// The synthetic document root kind used for the tree-build timing row.
///
/// The packs' event streams have no implicit root (`finish()` requires
/// exactly one), so the timing build wraps them in one node. The kind
/// value does not affect the build's cost; `u16::MAX - 3` mirrors the
/// packs' own implicit-root numbering slot (below the runtime-core
/// sentinels, collision-free).
const SYNTHETIC_ROOT: u16 = u16::MAX - 3;

/// One measured document.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Doc {
    /// The document's display name (file path or fixture label).
    pub name: String,
    /// The document source.
    pub source: String,
}

/// One §10.1 budget row.
#[derive(Debug, Clone, Copy)]
pub struct Budget {
    /// Stable row id (the JSON artifact's key).
    pub id: &'static str,
    /// Human-readable label (text render).
    pub label: &'static str,
    /// Measurement unit (`"ns/B"`, `"ns/node"`).
    pub unit: &'static str,
    /// The §10.1 limit.
    pub limit: f64,
    /// The packs the budget names (§10.1 scopes rows to packs); empty
    /// means every pack.
    pub applies_to: &'static [&'static str],
}

/// One measured document's numbers.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DocReport {
    /// Document name.
    pub name: String,
    /// Source length in bytes.
    pub bytes: u64,
    /// Token count (the pack's own token source).
    pub tokens: u64,
    /// Green-node count of the parsed tree (the root included).
    pub nodes: u64,
    /// Median full-parse cost per byte (ns/B).
    pub parse_ns_per_byte: f64,
    /// Median events→green build cost per node (ns/node), trivia
    /// excluded; `null` when the pack's event stream could not be
    /// processed structurally.
    pub tree_ns_per_node: Option<f64>,
    /// `render(parse(x)) == x` — the losslessness sanity gate (§3.3
    /// invariant; a bench on a non-lossless pack is a failure).
    pub lossless: bool,
}

/// One budget verdict.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BudgetVerdict {
    /// Budget id.
    pub id: String,
    /// Label.
    pub label: String,
    /// Unit.
    pub unit: String,
    /// The limit.
    pub limit: f64,
    /// The measured value the verdict compares (the worst document for
    /// this row's metric).
    pub measured: Option<f64>,
    /// `Some(true)`/`Some(false)` when judged; `null` when the row does
    /// not apply to the pack or the build is ungated (debug).
    pub pass: Option<bool>,
}

/// One baseline-comparison delta (§10.2 "report artifact" regression
/// view; deltas are informational — the budget gate is absolute).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Delta {
    /// Document name.
    pub name: String,
    /// The baseline's median ns/B.
    pub baseline_ns_per_byte: f64,
    /// This run's median ns/B.
    pub current_ns_per_byte: f64,
    /// Signed percentage change vs the baseline (positive = slower).
    pub delta_pct: f64,
}

/// The full report (the §10.2 artifact's content).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Report {
    /// The pack the report drove.
    pub pack: String,
    /// Timed runs per document (the median is reported).
    pub iters: u32,
    /// Whether budget rows are judged (release build) or informational.
    pub gated: bool,
    /// Per-document measurements.
    pub documents: Vec<DocReport>,
    /// Budget verdicts.
    pub budgets: Vec<BudgetVerdict>,
    /// Baseline deltas (empty unless a `--baseline` compare ran).
    pub deltas: Vec<Delta>,
}

/// The §10.1 budget rows measurable through the pack-registry seam.
#[must_use]
pub fn plan_budgets() -> Vec<Budget> {
    vec![
        Budget {
            id: "parse-full",
            label: "full parse (§10.1: ≤6 ns/B on JSON)",
            unit: "ns/B",
            limit: 6.0,
            applies_to: &["json"],
        },
        Budget {
            id: "tree-build",
            label: "tree build (§10.1: ≤4 ns/node amortized)",
            unit: "ns/node",
            limit: 4.0,
            applies_to: &[],
        },
    ]
}

/// The median of per-run durations, over the sorted runs (lower middle
/// for even counts — a pinned, deterministic choice).
#[must_use]
pub fn median_ns(runs: &[Duration]) -> u128 {
    let mut nanos: Vec<u128> = runs.iter().map(Duration::as_nanos).collect();
    nanos.sort_unstable();
    nanos[nanos.len() / 2]
}

/// Time `f` over `iters` runs and return the sorted-run median in ns.
fn timed<F: FnMut()>(iters: u32, mut f: F) -> u128 {
    let mut runs = Vec::with_capacity(usize::try_from(iters).unwrap_or(1));
    for _ in 0..iters {
        let start = Instant::now();
        f();
        runs.push(start.elapsed());
    }
    median_ns(&runs)
}

/// Measure a pack over documents: parse medians, tree-build medians,
/// token/node counts, and the losslessness sanity gate.
///
/// The returned report carries budget verdicts from [`plan_budgets`]
/// judged iff the build is a release build ([`evaluate`] re-judges with
/// an explicit table for tests and custom budgets).
#[must_use]
pub fn measure(entry: &PackEntry, docs: &[Doc], iters: u32) -> Report {
    let gated = cfg!(not(debug_assertions));
    let mut documents = Vec::with_capacity(docs.len());
    for doc in docs {
        let bytes = doc.source.len();
        let (_, token_ranges, _) = (entry.parse_events)(&doc.source);
        let tokens = token_ranges.len();

        // One untimed parse for structure + the losslessness gate.
        let tree = (entry.parse)(&doc.source);
        let (nodes, lossless) = match &tree {
            Ok(tree) => {
                let input = Source::from_str_unchecked(&doc.source);
                let lossless = tree.render(&input) == doc.source;
                (tree.node_count(), lossless)
            }
            Err(_) => (0, false),
        };

        // Full-parse median (the tree is dropped each run; black_box
        // keeps the allocation observable).
        let parse_ns = timed(iters, || {
            if let Ok(tree) = (entry.parse)(&doc.source) {
                std::hint::black_box(&tree);
            }
        });
        let parse_ns_per_byte = parse_ns as f64 / (bytes.max(1) as f64);

        // Tree-build median over the pack's own event stream (synthetic
        // root, trivia excluded — see the module docs for the scope).
        let tree_ns_per_node = tree_build_ns_per_node(entry, &doc.source, iters, nodes);

        documents.push(DocReport {
            name: doc.name.clone(),
            bytes: u64::try_from(bytes).unwrap_or(u64::MAX),
            tokens: u64::try_from(tokens).unwrap_or(u64::MAX),
            nodes: u64::try_from(nodes).unwrap_or(u64::MAX),
            parse_ns_per_byte,
            tree_ns_per_node,
            lossless,
        });
    }
    let mut report = Report {
        pack: entry.name.to_string(),
        iters,
        gated,
        documents,
        budgets: Vec::new(),
        deltas: Vec::new(),
    };
    let budgets = plan_budgets();
    let judged = evaluate(&report, &budgets, gated);
    report.budgets = judged.budgets;
    report
}

/// The tree-build timing row: median of `iters`
/// `process → drive_sink → finish` builds over the pack's event stream,
/// per green node. `None` when the stream is structurally malformed
/// (the losslessness row already fails in that case).
fn tree_build_ns_per_node(
    entry: &PackEntry,
    source: &str,
    iters: u32,
    nodes: usize,
) -> Option<f64> {
    // Precompute outside the timed region: the row measures the BUILD,
    // not the pack's event construction.
    let (events, token_ranges, _) = (entry.parse_events)(source);
    let mut wrapped = Vec::with_capacity(events.len() + 2);
    wrapped.push(runtime_core::events::Event::Start {
        kind: SYNTHETIC_ROOT,
        forward_parent: None,
    });
    wrapped.extend(events.iter().copied());
    wrapped.push(runtime_core::events::Event::Finish);
    let output = runtime_core::events::process(&wrapped).ok()?;
    let ranges: Vec<std::ops::Range<u32>> = token_ranges
        .iter()
        .map(|(_, range)| range.clone())
        .collect();
    let input = Source::from_str_unchecked(source);
    let build_ns = timed(iters, || {
        let cache = Arc::new(NodeCache::new());
        let mut builder = TreeBuilder::with_source(cache, &input);
        let built = drive_sink(&output, &ranges, &mut builder)
            .is_ok()
            .then(|| builder.finish().ok());
        std::hint::black_box(built);
    });
    if nodes == 0 {
        return None;
    }
    Some(build_ns as f64 / (nodes.max(1) as f64))
}

/// Judge budgets against a measured report. `gate == false` (debug
/// builds) reports every row unjudged; a budget whose `applies_to` list
/// excludes the report's pack is also unjudged (§10.1 scopes its rows).
#[must_use]
pub fn evaluate(measured: &Report, budgets: &[Budget], gate: bool) -> Report {
    let mut report = measured.clone();
    report.gated = gate;
    report.budgets = budgets
        .iter()
        .map(|budget| {
            let applies =
                budget.applies_to.is_empty() || budget.applies_to.contains(&measured.pack.as_str());
            let metric: Option<f64> = if applies {
                match budget.id {
                    "parse-full" => measured
                        .documents
                        .iter()
                        .map(|d| d.parse_ns_per_byte)
                        .fold(None, |worst: Option<f64>, v| {
                            Some(worst.map_or(v, |w| w.max(v)))
                        }),
                    "tree-build" => measured
                        .documents
                        .iter()
                        .filter_map(|d| d.tree_ns_per_node)
                        .fold(None, |worst: Option<f64>, v| {
                            Some(worst.map_or(v, |w| w.max(v)))
                        }),
                    _ => None,
                }
            } else {
                None
            };
            let pass = if !gate || metric.is_none() {
                None
            } else {
                Some(metric.unwrap_or(f64::INFINITY) <= budget.limit)
            };
            BudgetVerdict {
                id: budget.id.to_string(),
                label: budget.label.to_string(),
                unit: budget.unit.to_string(),
                limit: budget.limit,
                measured: metric,
                pass,
            }
        })
        .collect();
    report
}

/// Render the machine-readable report (deterministic: serde's struct
/// field order, two-space pretty indent, a trailing newline — the
/// trace/pgo artifact convention).
#[must_use]
pub fn render_json(report: &Report) -> String {
    let mut out = serde_json::to_string_pretty(report).unwrap_or_else(|_| "{}".to_string());
    out.push('\n');
    out
}

/// Render the human-readable report.
#[must_use]
pub fn render_text(report: &Report) -> String {
    let gate = if report.gated { "on" } else { "off" };
    let mut out = String::new();
    let _ = writeln!(
        out,
        "bench pack `{}`: {} document(s), median of {} run(s), budget gate: {gate}",
        report.pack,
        report.documents.len(),
        report.iters
    );
    for doc in &report.documents {
        let tree = doc
            .tree_ns_per_node
            .map_or_else(|| "n/a".to_string(), |v| format!("{v:.3}"));
        let lossless = if doc.lossless {
            "lossless"
        } else {
            "NOT LOSSLESS"
        };
        let _ = writeln!(
            out,
            "  {}: {} B — parse {:.3} ns/B, tree {tree} ns/node, {} tokens, {} nodes — {lossless}",
            doc.name, doc.bytes, doc.parse_ns_per_byte, doc.tokens, doc.nodes
        );
    }
    for budget in &report.budgets {
        let verdict = match (budget.pass, budget.measured) {
            (Some(true), Some(m)) => format!("PASS ({m:.3} {})", budget.unit),
            (Some(false), Some(m)) => {
                format!("FAIL ({m:.3} {} > {:.3})", budget.unit, budget.limit)
            }
            (None, Some(_)) if !report.gated => "n/a (informational: debug build)".to_string(),
            (None, _) => "n/a (budget does not apply to this pack)".to_string(),
            _ => "n/a".to_string(),
        };
        let _ = writeln!(out, "  budget {} — {verdict}", budget.label);
    }
    for delta in &report.deltas {
        let _ = writeln!(
            out,
            "  delta {}: {:.3} → {:.3} ns/B ({:+.1}%)",
            delta.name, delta.baseline_ns_per_byte, delta.current_ns_per_byte, delta.delta_pct
        );
    }
    let failed = report
        .budgets
        .iter()
        .filter(|b| b.pass == Some(false))
        .count();
    let broken = report.documents.iter().filter(|d| !d.lossless).count();
    if failed == 0 && broken == 0 {
        let _ = writeln!(out, "no budget failures");
    } else {
        let _ = writeln!(
            out,
            "{failed} budget failure(s), {broken} losslessness failure(s)"
        );
    }
    out
}

/// Write the §10.2 report artifact into `dir` as `bench-report.json`.
///
/// # Errors
/// Directory creation or file write failures ( bubbled as message
/// strings — the CLI's error convention).
pub fn save_baseline(report: &Report, dir: &Path) -> Result<String, String> {
    std::fs::create_dir_all(dir).map_err(|error| format!("{}: {error}", dir.display()))?;
    let path = dir.join(BASELINE_FILE);
    std::fs::write(&path, render_json(report))
        .map_err(|error| format!("{}: {error}", path.display()))?;
    Ok(path.display().to_string())
}

/// Load a saved baseline report.
///
/// # Errors
/// Read or JSON-decode failures (message strings — the CLI's error
/// convention).
pub fn load_baseline(path: &Path) -> Result<Report, String> {
    let text =
        std::fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?;
    serde_json::from_str(&text).map_err(|error| format!("{}: {error}", path.display()))
}

/// Compare a current report against a loaded baseline: one delta per
/// document present in both (matched by name), in report order.
#[must_use]
pub fn compare(current: &Report, baseline: &Report) -> Vec<Delta> {
    let mut deltas = Vec::new();
    for doc in &current.documents {
        let Some(old) = baseline.documents.iter().find(|d| d.name == doc.name) else {
            continue;
        };
        let delta_pct = if old.parse_ns_per_byte > 0.0 {
            (doc.parse_ns_per_byte - old.parse_ns_per_byte) / old.parse_ns_per_byte * 100.0
        } else {
            0.0
        };
        deltas.push(Delta {
            name: doc.name.clone(),
            baseline_ns_per_byte: old.parse_ns_per_byte,
            current_ns_per_byte: doc.parse_ns_per_byte,
            delta_pct,
        });
    }
    deltas
}
