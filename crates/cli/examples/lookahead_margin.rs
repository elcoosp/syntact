//! Example: the declared lookahead margin — roadmap §5.4 row 3's
//! *"`@reuse`, `@fragile`, `margin`, `context_key` | incremental
//! compiler | statement/block-level reuse, 25-char margin"* and §7.7's
//! reuse predicate list (*"…`end + recorded_lookahead_margin <
//! fragment.to` (lezer)"*).
//!
//! `@reuse`, `@fragile`, and the context hash shipped with the surface,
//! the fragile gate, and the region-switch key; `margin` is the row's
//! remaining datum. Now `margin=25` lowers into the rule IR
//! (`gir_ir::Rule::margin`), rides the descriptors (`RuleDesc::margin`),
//! and the emitted crate exports the annotated `(kind, extent)` pairs in
//! `RULE_MARGINS`; the reuse engine's region seam consumes the record
//! the way lezer's strict mode does (§2.8): a region whose parse peeked
//! past its own tokens is only reusable while the edit stays clear of
//! the peeked window ([`Rejection::LookaheadMargin`], counters zeroed,
//! stream still fresh-lex-identical). This example wires the annotation
//! to the gate the way a host does: one grammar declares the margin on
//! a reuse root, the lowering's descriptors say which kinds record how
//! far their parse peeks, and the same token-invisible whitespace edit
//! in the peeked gap reparses with the credit granted (beyond the
//! margin) and refused (inside it) — the host's signal to drop the old
//! region tree and parse fresh.
//!
//! Run: `cargo run -p cli --example lookahead_margin`

use incremental::{ContextHash, Edit, Engine, Lexer, Outcome, Rejection};

/// A real hand lexer over the JSON pack's kind constants (the
/// `region_gate.rs` fixture — the host's region stream, lexed
/// deterministically so the margin-window fast path can hit).
struct JsonLexer;
impl Lexer for JsonLexer {
    fn lex(&self, source: &str) -> Vec<(u16, std::ops::Range<u32>)> {
        let bytes = source.as_bytes();
        let mut out: Vec<(u16, std::ops::Range<u32>)> = Vec::new();
        let mut pos: usize = 0;
        while pos < bytes.len() {
            let start = pos;
            let kind = match bytes[pos] {
                b' ' | b'\t' | b'\r' | b'\n' => {
                    pos += 1;
                    continue;
                }
                b'{' => packs_json::reference::token_kinds::LBRACE,
                b'}' => packs_json::reference::token_kinds::RBRACE,
                b'"' => {
                    pos += 1;
                    while pos < bytes.len() && bytes[pos] != b'"' {
                        pos += 1;
                    }
                    pos += 1;
                    packs_json::kinds::STRING
                }
                _ => {
                    while pos < bytes.len()
                        && !matches!(
                            bytes[pos],
                            b' ' | b'\t' | b'\r' | b'\n' | b'{' | b'}' | b'"'
                        )
                    {
                        pos += 1;
                    }
                    packs_json::kinds::NUMBER
                }
            };
            pos += 1;
            out.push((kind, (start as u32)..(pos as u32)));
        }
        out
    }
}

/// One grammar, two roots over the same body: `plain` records no
/// margin, `peeking` declares `margin=5` — the rule's parse may peek
/// five bytes past its own tokens (a trailing-comma lookahead, the
/// lezer fragment margin).
const GRAMMAR: &str = r#"
language "s" version="1.0.0" extension="s"

tokens {
    open kind=lit "("
    close kind=lit ")"
    x    kind=lit "x"
    ws   kind=re "[ \t\r\n]+" trivia="true"
}

grammar {
    plain   node="true" reuse="true" kind=seq open x close
    peeking node="true" reuse="true" margin=5 kind=seq open x close
}
"#;

fn main() {
    // The annotation half: surface → IR → descriptors.
    let grammar = gir_syntax::load_grammar(GRAMMAR).expect("grammar loads");
    let lowered = descent_lower::lower(&grammar).expect("grammar lowers");
    let margins: Vec<(u16, u32)> = lowered
        .desc
        .rules
        .iter()
        .filter_map(|rule| rule.margin.map(|extent| (rule.node_kind, extent)))
        .collect();
    println!("grammar roots: 2 rules, margins: {margins:?}");
    println!("  (the emitted crate exports the same pairs as RULE_MARGINS)");

    // The gate half: the host's region stream through the reuse
    // engine — a real pack's kind space (json), the reused object
    // followed by a whitespace gap the parse peeked over, then the
    // stream's continuation. One token-invisible whitespace edit, two
    // positions: inside the peeked window (refused) and beyond it
    // (granted).
    let engine = Engine { lexer: &JsonLexer };
    let head = "{\"n\": 42}";
    let gap = "          "; // 10 bytes — the peek ran 5 into it
    let tail = ", \"k\": 1";
    let old = format!("{head}{gap}{tail}");
    let tokens = engine.lexer.lex(&old);
    let region_end = head.len() as u32;
    let key = ContextHash::region("json");
    let brackets = [(
        packs_json::reference::token_kinds::LBRACE,
        packs_json::reference::token_kinds::RBRACE,
    )];

    for (label, at) in [
        ("inside the peeked window (+2)", head.len() + 2),
        ("beyond the peeked window (+7)", head.len() + 7),
    ] {
        // The whitespace edit leaves every token kind and span intact.
        let edit = Edit::replace(at, at + 3, "   ");
        let outcome: Outcome = engine.incremental_edit_with_region_margin(
            &old,
            &tokens,
            key,
            edit.clone(),
            &brackets,
            key,
            region_end,
            5,
        );
        println!("--- {label} ---");
        println!(
            "  rejection: {:?}, fast_path_hits: {}, reused_tokens: {}",
            outcome.rejection.map(|rejection| match rejection {
                Rejection::LookaheadMargin => "LookaheadMargin",
                Rejection::RegionSwitch => "RegionSwitch",
                _ => "other",
            }),
            outcome.stats.fast_path_hits,
            outcome.stats.reused_tokens,
        );
        // The refusal only drops the credit — the stream is always the
        // fresh lex (the issue 030 equivalence gate); what the host
        // does with the refusal is drop its old region tree.
        let fresh = engine.lexer.lex(&edit.apply(&old));
        assert_eq!(outcome.tokens, fresh, "the stream stays fresh");
    }
}
