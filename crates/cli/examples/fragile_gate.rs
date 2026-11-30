//! Example: the fragile annotation — roadmap §5.4 row 3's
//! *"`@reuse`, `@fragile`, `margin`, `context_key` | incremental
//! compiler | statement/block-level reuse, 25-char margin"* and §7.7's
//! reuse predicate list (*"A subtree is reusable iff all hold …
//! `!has_changes && !is_error && !is_missing && !is_fragile`"*).
//!
//! The `@reuse` half shipped with the surface (issue 030's
//! `reuse="true"`); the IR field shipped too (`gir_ir::Rule::fragile`,
//! "speculative-parse boundary") — but the surface could not declare
//! it and no gate consumed it. Now `fragile="true"` lowers into the
//! rule IR, rides the descriptors (`RuleDesc::fragile`), and the
//! emitted crate exports the annotated kinds in `FRAGILE_RULE_KINDS`;
//! the reuse engine's region seam refuses the credit for a fragile
//! region ([`Rejection::FragileRegion`], counters zeroed, stream still
//! fresh-lex-identical). This example wires the annotation to the gate
//! the way a host does: one grammar declares `fragile="true"` on one
//! root rule, the lowering's descriptors say which kinds are
//! boundaries, and the same region edit reparses with the credit
//! granted (clear root) and refused (fragile root) — the host's signal
//! to drop the old region tree and parse fresh.
//!
//! Run: `cargo run -p cli --example fragile_gate`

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

/// One grammar, two roots over the same body: `outer` is a plain
/// container, `fragile_outer` declares `fragile="true"` — the
/// speculative-parse boundary. (The body is deliberately trivial: the
/// gate keys on the region's ROOT kind, which is what a host maps its
/// regions to.)
const GRAMMAR: &str = r#"
language "s" version="1.0.0" extension="s"

tokens {
    open kind=lit "("
    close kind=lit ")"
    x    kind=lit "x"
    ws   kind=re "[ \t\r\n]+" trivia="true"
}

grammar {
    outer         node="true" kind=seq open x close
    fragile_outer node="true" fragile="true" kind=seq open x close
}
"#;

fn main() {
    // The annotation half: surface → IR → descriptors.
    let grammar = gir_syntax::load_grammar(GRAMMAR).expect("grammar loads");
    let lowered = descent_lower::lower(&grammar).expect("grammar lowers");
    let fragile_kinds: Vec<u16> = lowered
        .desc
        .rules
        .iter()
        .filter(|rule| rule.fragile)
        .map(|rule| rule.node_kind)
        .collect();
    println!("grammar roots: 2 rules, fragile kinds: {fragile_kinds:?}");
    println!("  (the emitted crate exports the same list as FRAGILE_RULE_KINDS)");

    // The gate half: the host's region stream through the reuse
    // engine — a real pack's kind space (json), edited once.
    let engine = Engine { lexer: &JsonLexer };
    let old = "{\"name\": \"syntact\", \"n\": 42}";
    let tokens = engine.lexer.lex(old);
    let start = old.find("42").expect("fixture number");
    let edit = Edit::replace(start, start + 2, "43");
    let key = ContextHash::region("json");
    let brackets = [(
        packs_json::reference::token_kinds::LBRACE,
        packs_json::reference::token_kinds::RBRACE,
    )];

    for (label, fragile) in [
        ("clear root (no boundary)", false),
        ("fragile root (fragile=\"true\")", true),
    ] {
        let outcome: Outcome = engine.incremental_edit_with_region_safety(
            old,
            &tokens,
            key,
            edit.clone(),
            &brackets,
            key,
            fragile,
        );
        println!("--- {label} ---");
        println!(
            "  rejection: {:?}, fast_path_hits: {}, reused_tokens: {}",
            outcome.rejection.map(|rejection| match rejection {
                Rejection::FragileRegion => "FragileRegion",
                Rejection::RegionSwitch => "RegionSwitch",
                _ => "other",
            }),
            outcome.stats.fast_path_hits,
            outcome.stats.reused_tokens,
        );
        // The refusal only drops the credit — the stream is always the
        // fresh lex (the issue 030 equivalence gate); what the host
        // does with the refusal is drop its old region tree.
        let fresh = engine.lexer.lex(&edit.apply(old));
        assert_eq!(outcome.tokens, fresh, "the stream stays fresh");
    }
}
