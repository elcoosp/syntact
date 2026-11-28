//! # Consumer example — the generated parser's incremental reuse seam
//!
//! Demonstrates the §7.7 reuse engine as the generated crate ships it
//! (issue 045's named gap, closed): edit a document, reparse through
//! `generated_json::incremental_edit` — the margin-window fast path
//! splices the stream without relexing everything — and through
//! `generated_json::incremental_edit_with_brackets`, the §7.7
//! balanced-block fast path over the grammar's `BRACKET_PAIRS`. Both
//! guarantee the §7.7 equivalence: the outcome equals a full lex of the
//! new source, gated in `crates/generated-json/tests/incremental_reuse.rs`.
//!
//! Run with:
//!
//! ```sh
//! cargo run -p bench --example generated_incremental
//! ```

use incremental::Edit;

/// A well-formed fixture with nested blocks (braces + brackets).
const DOC: &str = r#"{
  "name": "syntact",
  "n": 42,
  "tags": ["parser", "toolkit", null]
}"#;

fn main() {
    // The old token stream comes from the generated crate itself: the
    // clean-feed side table is the reuse engine's oracle.
    let old_tokens = generated_json::scanner::feed(DOC);
    println!("old stream: {} tokens", old_tokens.len());

    // 1. Single-token edit (`42` → `43`): the margin-window fast path
    //    relexes only the damaged window and splices.
    let start = DOC.find("42").expect("fixture number present");
    let edit = Edit::replace(start, start + 2, "43");
    let outcome = generated_json::incremental_edit(DOC, &old_tokens, edit.clone());
    println!(
        "single-token edit: fast_path_hits={} reused_tokens={} changed={:?}",
        outcome.stats.fast_path_hits, outcome.stats.reused_tokens, outcome.changed
    );
    let fresh = generated_json::scanner::feed(&edit.apply(DOC));
    assert_eq!(outcome.tokens, fresh, "§7.7 equivalence on the margin path");

    // 2. Multi-token edit inside one block (`"parser", "toolkit"` →
    //    `"parser"`): the margin-window predicate rejects the damage
    //    (more than one token), the balanced-block path relexes only the
    //    damaged `[...]` block over `BRACKET_PAIRS`.
    let start = DOC
        .find("\"parser\", \"toolkit\"")
        .expect("fixture array present");
    let edit = Edit::replace(start, start + 19, "\"parser\"");
    let margin_only = generated_json::incremental_edit(DOC, &old_tokens, edit.clone());
    let block = generated_json::incremental_edit_with_brackets(DOC, &old_tokens, edit.clone());
    println!(
        "block edit: margin rejection={:?} block fast_path_hits={} pairs={BRACKET_PAIRS:?}",
        margin_only.rejection,
        block.stats.fast_path_hits,
        BRACKET_PAIRS = generated_json::BRACKET_PAIRS
    );
    let fresh = generated_json::scanner::feed(&edit.apply(DOC));
    assert_eq!(block.tokens, fresh, "§7.7 equivalence on the block path");

    println!("both paths equal a full lex of the new source — lossless reuse");
}
