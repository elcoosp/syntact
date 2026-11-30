//! Example: the §7.5 missing markers — *"Missing mandatory items become
//! **missing markers** with empty spans at `prev_token_end`
//! (biome/ruff)"* (roadmap §7.5, recovery layer 1).
//!
//! The walk: lower the JSON fixture through the compiler pipeline, run
//! the descent engine over two malformed documents — a value missing
//! before a sync-protected closer, and an array cut off before its
//! closer — and show, per site, the diagnostics contract (severity,
//! provenance, the expected-set clause rendered through the grammar's
//! own token names — the engine-side [`runtime_core::diagnostic::
//! ErrorSite`] carries kinds, the host renders them) plus the
//! zero-width [`runtime_core::MISSING_KIND`] marker the run and the
//! tree carry: rendered as nothing (byte-faithful), costed at
//! [`runtime_core::tree::ERROR_COST_PER_MISSING`], and a ready-made
//! squiggle anchor for editors (the pack-LSP outline already projects
//! marker spans this way).
//!
//! Run: `cargo run -p cli --example missing_markers`

use descent::{green_tree, parse_events};
use descent_lower::{JSON_GRAMMAR, lower};
use gir_syntax::load_grammar;
use lexgen::compile;
use runtime_core::diagnostic::TokenSet;
use runtime_core::input::Source;
use runtime_core::tree::ERROR_COST_PER_MISSING;

/// The host-side kind→name table: the grammar's non-trivia tokens in
/// feed-kind order ([`descent_lower::Lowered::kind_of_token`] maps each
/// token id to the scanner's feed kind). Literal tokens display their
/// spelling; regex tokens display their declared name.
fn kind_names(grammar: &gir_ir::Grammar, lowered: &descent_lower::Lowered) -> Vec<(u16, String)> {
    grammar
        .tokens
        .iter()
        .filter(|token| !token.trivia)
        .map(|token| {
            let display = match &token.pattern {
                gir_ir::TokenPattern::Lit { text } => text.clone(),
                gir_ir::TokenPattern::Re { .. } => grammar.interner.lookup(token.name).to_owned(),
            };
            (lowered.kind_of_token[usize::from(token.id.0)], display)
        })
        .collect()
}

/// The §7.5 clause a host renders for an engine-side site — the
/// [`runtime_core::diagnostic::render_expected`] format (``expected one
/// of `;`, `}`, end of input``) over the grammar's own names.
fn render_site(expected: TokenSet, names: &[(u16, String)], at_eof: bool) -> String {
    let spellings: Vec<String> = expected
        .kinds()
        .into_iter()
        .filter_map(|kind| {
            names
                .iter()
                .find(|(feed_kind, _)| *feed_kind == kind)
                .map(|(_, name)| format!("`{name}`"))
        })
        .collect();
    if spellings.is_empty() {
        if at_eof {
            return "expected end of input".to_owned();
        }
        return String::new();
    }
    let mut out = format!("expected one of {}", spellings.join(", "));
    if at_eof {
        out.push_str(", or end of input");
    }
    out
}

fn main() {
    let grammar = load_grammar(JSON_GRAMMAR).expect("fixture loads");
    let lowered = lower(&grammar).expect("fixture lowers");
    let scanner = compile(&grammar).expect("fixture lexes");
    let names = kind_names(&grammar, &lowered);

    for (label, source) in [
        ("sync-protected closer", "{\"a\": }"),
        ("end of input", "[1, 2"),
    ] {
        println!("--- {label}: {source:?} ---");
        let feed = lowered.feed(&scanner, source);
        let run = parse_events(&lowered.desc, &feed, source);
        for site in &run.error_sites {
            println!(
                "  error site: severity={:?} provenance={:?} at_eof={}",
                site.severity, site.provenance, site.at_eof,
            );
            println!(
                "    expectation: {}",
                render_site(site.expected, &names, site.at_eof)
            );
        }
        for (kind, range) in run
            .tokens
            .iter()
            .filter(|(kind, _)| *kind == runtime_core::MISSING_KIND)
        {
            println!(
                "  missing marker: kind={kind} span={}..{} (zero-width, at prev_token_end)",
                range.start, range.end,
            );
        }
        let tree = green_tree(&run, source, generated_json::ROOT_KIND, 14)
            .expect("tree integration never fails structurally");
        println!(
            "  tree: render={} bytes (byte-faithful), error_cost={} (one missing token = {})",
            tree.render(&Source::from_str_unchecked(source)).len(),
            tree.error_cost,
            ERROR_COST_PER_MISSING,
        );
        println!();
    }
}
