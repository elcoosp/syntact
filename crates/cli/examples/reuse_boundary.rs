//! Example: the reuse boundary — roadmap §5.4 row 3's
//! *"`@reuse`, `@fragile`, `margin`, `context_key` | incremental
//! compiler | statement/block-level reuse, 25-char margin"* and §6.1
//! pass 9's *"Reuse-boundary inference — choose node kinds worth
//! `parse_state`-stamping"*.
//!
//! The `reuse="true"` surface key and the `gir_ir::Rule::reuse` field
//! shipped with issue 030, but no descriptor carried the flag and no
//! consumer consulted it — the row's other three data all had their
//! end-to-end wiring (`fragile`, `margin`, the region-switch context
//! hash) while `@reuse` stayed a declaration. Now the flag rides the
//! descriptors (`RuleDesc::reuse`), the emitted crate exports the
//! annotated kinds in `REUSE_RULE_KINDS`, and the reuse engine's
//! region seam consumes the selection: a region rooted at a declared
//! boundary keeps the reuse credit, a region rooted outside it is
//! refused the credit ([`Rejection::UndeclaredReuseBoundary`],
//! counters zeroed, stream still fresh-lex-identical) — §5.3's
//! *"value is cheap; objects/arrays are worth reusing"* as a gate.
//! This example wires the annotation to the gate the way a host does:
//! one grammar declares `reuse="true"` on one root, the lowering's
//! descriptors say which kinds are boundaries, and the same region
//! edit reparses with the credit granted (declared root) and refused
//! (undeclared root).
//!
//! Run: `cargo run -p cli --example reuse_boundary`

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

/// One grammar, two roots over the same body: `kept` declares
/// `reuse="true"` — the boundary the host keys its reuse
/// bookkeeping on; `cheap` does not (§5.3's "value is cheap"). (The
/// body is deliberately trivial: the gate keys on the region's ROOT
/// kind, which is what a host maps its regions to.)
const GRAMMAR: &str = r#"
language "s" version="1.0.0" extension="s"

tokens {
    open kind=lit "("
    close kind=lit ")"
    x    kind=lit "x"
    ws   kind=re "[ \t\r\n]+" trivia="true"
}

grammar {
    kept  node="true" reuse="true" kind=seq open x close
    cheap node="true" kind=seq open x close
}
"#;

fn main() {
    // The annotation half: surface → IR → descriptors.
    let grammar = gir_syntax::load_grammar(GRAMMAR).expect("grammar loads");
    let lowered = descent_lower::lower(&grammar).expect("grammar lowers");
    let reuse_kinds: Vec<u16> = lowered
        .desc
        .rules
        .iter()
        .filter(|rule| rule.reuse)
        .map(|rule| rule.node_kind)
        .collect();
    println!("grammar roots: 2 rules, reuse-boundary kinds: {reuse_kinds:?}");
    println!("  (the emitted crate exports the same list as REUSE_RULE_KINDS)");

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

    for (label, boundary) in [
        ("declared boundary (reuse=\"true\")", true),
        ("undeclared boundary (value is cheap)", false),
    ] {
        let outcome: Outcome = engine.incremental_edit_with_region_boundary(
            old,
            &tokens,
            key,
            edit.clone(),
            &brackets,
            key,
            boundary,
        );
        println!("--- {label} ---");
        println!(
            "  rejection: {:?}, fast_path_hits: {}, reused_tokens: {}",
            outcome.rejection.map(|rejection| match rejection {
                Rejection::UndeclaredReuseBoundary => "UndeclaredReuseBoundary",
                Rejection::RegionSwitch => "RegionSwitch",
                _ => "other",
            }),
            outcome.stats.fast_path_hits,
            outcome.stats.reused_tokens,
        );
        // The refusal only drops the credit — the stream is always the
        // fresh lex (the issue 030 equivalence gate); what the host
        // does with the refusal is reparse the region fresh.
        let fresh = engine.lexer.lex(&edit.apply(old));
        assert_eq!(outcome.tokens, fresh, "the stream stays fresh");
    }
}
