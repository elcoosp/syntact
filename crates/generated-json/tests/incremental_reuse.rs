//! Integration gate — the generated parser's incremental reuse seam.
//!
//! Pins the plan acceptance criterion (`issues/done/045-codegen-descent-emission.md`,
//! "Remaining gaps": "the emitted parser does not yet stamp `parse_state`
//! for incremental reuse (roadmap §7.7); the generated code is
//! full-parse only"): the generated JSON crate is no longer full-parse
//! only. It ships the §7.7 reuse engine wired over its own clean-feed
//! token stream (`scanner::feed`), with the §7.7 correctness gate —
//! the engine's result equals a full lex of the new source on every
//! edit — and observable fast-path reuse (margin window, then the
//! balanced-block accelerator over the grammar's bracket pairs).

use std::ops::Range;

use incremental::{Edit, Outcome};

/// The generated crate's clean-feed token stream (trivia dropped,
/// unmatched characters riding the bad sentinel — the engine contract).
fn feed(source: &str) -> Vec<(u16, Range<u32>)> {
    generated_json::scanner::feed(source)
}

/// Drive the margin-window fast path.
fn reparse(old: &str, edit: Edit) -> Outcome {
    let old_tokens = feed(old);
    generated_json::incremental_edit(old, &old_tokens, edit)
}

#[test]
fn single_token_edit_splices_without_a_full_relex() {
    let old = r#"{"name": "syntact", "n": 42}"#;
    let start = old.find("42").expect("fixture number present");
    let edit = Edit::replace(start, start + 2, "43");
    let outcome = reparse(old, edit.clone());
    assert_eq!(
        outcome.stats.fast_path_hits, 1,
        "the margin-window fast path splices the single-token edit"
    );
    let fresh = feed(&edit.apply(old));
    assert_eq!(
        outcome.tokens, fresh,
        "§7.7 equivalence: the spliced stream equals a full lex of the new source"
    );
}

#[test]
fn balanced_block_edit_reuses_the_block_and_the_margin_path_rejects() {
    let old = r#"{"a": [1, 2], "b": 3}"#;
    // Damage three tokens at once — `1, 2` collapses into `9` — while
    // the block's boundary tokens (`[` and `]`) stay untouched, which
    // is exactly the containment the balanced-block predicate requires.
    let start = old.find("[1, 2]").expect("fixture array present");
    let edit = Edit::replace(start + 1, start + 5, "9");
    let old_tokens = feed(old);
    // Without the bracket table the margin-window predicate rejects the
    // multi-token damage and the engine falls back to the full relex.
    let margin_only = generated_json::incremental_edit(old, &old_tokens, edit.clone());
    assert_eq!(
        margin_only.stats.fast_path_hits, 0,
        "margin window alone cannot splice multi-token damage"
    );
    assert_eq!(
        margin_only.tokens,
        feed(&edit.apply(old)),
        "fallback equivalence"
    );
    // With the grammar's block families the balanced-block fast path
    // relexes only the damaged `[...]` block and splices the rest.
    let block = generated_json::incremental_edit_with_brackets(old, &old_tokens, edit.clone());
    assert_eq!(
        block.stats.fast_path_hits, 1,
        "the balanced-block fast path splices the block edit"
    );
    assert_eq!(
        block.tokens,
        feed(&edit.apply(old)),
        "block-splice equivalence"
    );
}

#[test]
fn malformed_old_source_stays_equivalent() {
    let old = "{\"a\": [1, 2}"; // recovery region: `2}` rides the bad sentinel
    let start = old.find('2').expect("fixture number present");
    let edit = Edit::replace(start, start + 1, "7");
    let outcome = reparse(old, edit.clone());
    let fresh = feed(&edit.apply(old));
    assert_eq!(
        outcome.tokens, fresh,
        "equivalence holds through recovery regions (error tokens ride their own kind)"
    );
}

#[test]
fn changed_ranges_pin_the_edited_token() {
    let old = r#"{"a": 1}"#;
    let start = old.find('1').expect("fixture number present");
    let edit = Edit::replace(start, start + 1, "22");
    let outcome = reparse(old, edit.clone());
    assert!(
        !outcome.changed.is_empty(),
        "downstream invalidation gets at least one changed range"
    );
    for range in &outcome.changed {
        assert!(
            range.start >= start.saturating_sub(1) && range.end <= start + 3,
            "changed range {range:?} stays around the edited token"
        );
    }
}

#[test]
fn bracket_pairs_pin_the_json_block_families() {
    use generated_json::kinds::tokens::{TOKEN_2, TOKEN_3, TOKEN_4, TOKEN_5};
    assert_eq!(
        generated_json::BRACKET_PAIRS,
        &[(TOKEN_2, TOKEN_3), (TOKEN_4, TOKEN_5)],
        "the emitted block families: braces then brackets (declaration order)"
    );
}
