//! The §6.2 ambiguity heatmap gate: per-rule conflict density over
//! corpus profile.
//!
//! Plan line pinned (§6.2): *"ambiguity heatmap:  per-rule conflict
//! density over corpus profile"* — the determinism report's fourth
//! output artifact. The static half (the report's conflict sites and
//! ambiguity marks, attributed to rules) joins the dynamic half (the
//! table driver's conflict-state decisions over a corpus, `StateVisits`
//! from the trace seam): each conflict-bearing rule reports how many
//! conflict decisions the corpus actually drove through its region and
//! the density per token consumed. Rules the corpus never exercises
//! render `profiled=false` — their ambiguity is latent, not measured.

use gir_analysis::DeterminismReport;
use gir_analysis::heatmap::{AmbiguityHeatmap, ConflictProfile, profile};
use gir_ir::Grammar;
use gir_syntax::load_grammar;
use lr_shadow::{Automaton, Look};

/// Two independent conflict regions behind an LL(1)-clean dispatch:
/// `region_a` contends on `a` (p/q), `region_b` on `b` (u/v). A corpus
/// of `a` documents exercises only the first region — the second's
/// contention stays unprofiled.
const TWO_REGIONS_GIR: &str = r#"
language "heat" version="1.0.0"

tokens {
    a kind=lit "a"
    b kind=lit "b"
}

grammar {
    document kind=alt region_a region_b
    region_a kind=alt p q
    region_b kind=alt u v
    p kind=seq a
    q kind=seq a
    u kind=seq b
    v kind=seq b
}
"#;

/// Token id by name in a fixture grammar.
fn tok(grammar: &Grammar, name: &str) -> gir_ir::TokenId {
    grammar
        .tokens
        .iter()
        .find(|token| grammar.interner.lookup(token.name) == name)
        .expect("fixture token")
        .id
}

/// The scanner-equivalent feed: one `Look` per named token.
fn feed(grammar: &Grammar, names: &[&str]) -> Vec<Look> {
    names
        .iter()
        .map(|name| Look::token(tok(grammar, name)))
        .collect()
}

/// Rule id by name in a fixture grammar.
fn rule(grammar: &Grammar, name: &str) -> gir_ir::RuleId {
    grammar
        .rules
        .iter()
        .find(|rule| grammar.interner.lookup(rule.name) == name)
        .expect("fixture rule")
        .id
}

/// The full pipeline over a fixture: report + profile + heatmap.
fn heatmap_for(feeds: &[Vec<Look>]) -> (Grammar, AmbiguityHeatmap) {
    let grammar = load_grammar(TWO_REGIONS_GIR).expect("fixture loads");
    let automaton = Automaton::build(&grammar);
    let report = DeterminismReport::compute_with_ambiguities(&grammar, &automaton);
    let corpus = profile(&automaton, feeds);
    let heatmap = AmbiguityHeatmap::compute(&report, &grammar, &corpus);
    (grammar, heatmap)
}

#[test]
fn the_heatmap_pins_per_rule_conflict_density_over_the_corpus() {
    let grammar = load_grammar(TWO_REGIONS_GIR).expect("loads");
    // Two `a` documents and three `b` documents: five tokens total.
    let corpus = vec![
        feed(&grammar, &["a"]),
        feed(&grammar, &["a"]),
        feed(&grammar, &["b"]),
        feed(&grammar, &["b"]),
        feed(&grammar, &["b"]),
    ];
    let (grammar, heatmap) = heatmap_for(&corpus);

    // The profile: every conflict decision the corpus drove through a
    // marked region, attributed to the marks' rules.
    let p = rule(&grammar, "p");
    let u = rule(&grammar, "u");
    let row_p = heatmap.row(p).expect("p carries an ambiguity mark");
    let row_u = heatmap.row(u).expect("u carries an ambiguity mark");
    assert_eq!(row_p.decisions, 2, "two a-documents drive p's contention");
    assert_eq!(row_u.decisions, 3, "three b-documents drive u's contention");
    assert!(row_p.profiled && row_u.profiled);

    assert_eq!(heatmap.documents, 5, "every feed counts as a document");
    assert_eq!(heatmap.tokens, 5, "every non-trivia token counts");
    assert_eq!(
        heatmap.accepted, 5,
        "all feeds accept (each region resolves)"
    );

    // The densities render in the row (2/5 and 3/5 tokens).
    let rendered = format!("{heatmap}");
    assert!(
        rendered.contains("density=0.400") && rendered.contains("density=0.600"),
        "the per-rule density renders:\n{rendered}"
    );
}

#[test]
fn the_corpus_can_leave_conflict_regions_unprofiled() {
    let grammar = load_grammar(TWO_REGIONS_GIR).expect("loads");
    let (grammar, heatmap) = heatmap_for(&[feed(&grammar, &["a"])]);

    let p = rule(&grammar, "p");
    let u = rule(&grammar, "u");
    let row_p = heatmap.row(p).expect("p row");
    let row_u = heatmap.row(u).expect("u row");
    assert_eq!(row_p.decisions, 1, "the a-document drives p's contention");
    assert!(row_p.profiled, "the corpus reached p's region");
    assert_eq!(row_u.decisions, 0, "no b-document ever ran");
    assert!(
        !row_u.profiled,
        "u's ambiguity is latent: the corpus never exercises it"
    );

    let rendered = format!("{heatmap}");
    assert!(
        rendered.contains("density=1.000"),
        "p's density renders (1 decision over 1 token):\n{rendered}"
    );
}

#[test]
fn an_empty_corpus_profiles_nothing() {
    let (_grammar, heatmap) = heatmap_for(&[]);

    assert_eq!(heatmap.documents, 0);
    assert_eq!(heatmap.tokens, 0);
    assert!(
        heatmap.rows.iter().all(|row| !row.profiled),
        "nothing is profiled without a corpus"
    );
    let rendered = format!("{heatmap}");
    assert!(
        !rendered.contains("density=0.000") || rendered.contains("profiled=false"),
        "zero density without a corpus renders as unprofiled:\n{rendered}"
    );
}

#[test]
fn the_heatmap_rows_carry_the_static_report_counts() {
    let grammar = load_grammar(TWO_REGIONS_GIR).expect("loads");
    let (grammar, heatmap) = heatmap_for(&[feed(&grammar, &["a"])]);

    // The LL(1) conflict sites sit on the dispatch rules; the ambiguity
    // marks attribute to the first declaring origin of each contending
    // pair (p, u). Both kinds of row render their static counts.
    let region_a = rule(&grammar, "region_a");
    let p = rule(&grammar, "p");
    let row_region_a = heatmap.row(region_a).expect("region_a row");
    let row_p = heatmap.row(p).expect("p row");
    assert_eq!(row_region_a.sites, 1, "region_a's dispatch conflict site");
    assert_eq!(
        row_region_a.ambiguities, 0,
        "no mark attributes to region_a"
    );
    assert_eq!(row_p.sites, 0, "p hosts no LL(1) site of its own");
    assert_eq!(row_p.ambiguities, 1, "the p/q mark attributes to p");
}

#[test]
fn the_heatmap_render_is_byte_stable() {
    let grammar = load_grammar(TWO_REGIONS_GIR).expect("loads");
    let (_grammar, heatmap) = heatmap_for(&[
        feed(&grammar, &["a"]),
        feed(&grammar, &["b"]),
        feed(&grammar, &["b"]),
    ]);

    let first = format!("{heatmap}");
    let second = format!("{heatmap}");
    assert_eq!(
        first, second,
        "ADR-013: identical inputs render identically"
    );
    assert!(
        first.contains("heatmap rule"),
        "one line per conflict-bearing rule:\n{first}"
    );
    assert!(
        first.contains("density="),
        "the density column renders:\n{first}"
    );
    assert!(
        first.contains("profiled=false"),
        "unprofiled rows render:\n{first}"
    );
    assert!(
        first.contains("heatmap: ") && first.contains("conflict-bearing rule"),
        "the summary line renders:\n{first}"
    );
}

#[test]
fn the_profile_itself_is_deterministic() {
    let grammar = load_grammar(TWO_REGIONS_GIR).expect("fixture loads");
    let automaton = Automaton::build(&grammar);
    let feeds = vec![feed(&grammar, &["a"]), feed(&grammar, &["b"])];

    let first: ConflictProfile = profile(&automaton, &feeds);
    let second: ConflictProfile = profile(&automaton, &feeds);
    assert_eq!(first, second, "the same corpus always profiles the same");
}
