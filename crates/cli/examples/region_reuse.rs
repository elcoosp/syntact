//! Example: the region-switch reuse key — §16.C.2's context-hash half
//! ("per-region grammar switch with context hashes"), the part the
//! switch's CHANGELOG entry named "remains future work".
//!
//! The switch (`pack_registry::parse_code_regions`) resolves each
//! Markdown fence to a pack; every region's token stream is produced in
//! that pack's own kind space. Reparsing a region after an edit is
//! keyed on that resolution: [`incremental::ContextHash::region`] of
//! the resolved pack feeds the engine's region gate, and a switch
//! (`json` → `toml`) refuses the reuse credit — lezer's strict
//! context-hash discipline (§2.8) — while equal keys reuse the stream
//! exactly like the plain edit.
//!
//! Run: `cargo run -p cli --example region_reuse`

use incremental::engine::ParseLexer;
use incremental::{ContextHash, Edit, Engine, Rejection};
use pack_registry::PackRegistry;

fn main() {
    let registry = PackRegistry::reference();

    // 1. The old host document and its switched regions.
    let old_doc = "# Demo\n\n```json\n{\"name\": \"syntact\", \"n\": 42}\n```\n\ntail\n";
    let old_regions = registry
        .parse_code_regions("markdown", old_doc)
        .expect("markdown hosts regions");
    let old_region = &old_regions[0];
    let old_body = &old_doc[old_region.body.start as usize..old_region.body.end as usize];
    println!(
        "old host: fence resolves to `{}` (body {} bytes)",
        old_region.language,
        old_body.len()
    );

    // 2. The same region reparsed under the SAME pack: the gate is a
    //    pass-through — the outcome equals the plain edit.
    let json = registry.get("json").expect("json registered");
    let engine = Engine {
        lexer: &ParseLexer {
            parse: move |src| (json.parse_events)(src).1,
        },
    };
    let old_tokens = engine.lexer.lex(old_body);
    let number_start = old_body.find("42").expect("fixture number");
    let same_pack_edit = Edit::replace(number_start, number_start + 2, "43");
    let outcome = engine.incremental_edit_with_region(
        old_body,
        &old_tokens,
        ContextHash::region("json"),
        same_pack_edit,
        &[],
        ContextHash::region("json"),
    );
    println!(
        "same-pack reparse: rejection = {:?}, fast-path hits = {} — the plain edit's outcome",
        outcome.rejection, outcome.stats.fast_path_hits
    );

    // 3. The fence retyped `json` → `toml`: the switch now resolves the
    //    region to a different pack — a different kind space. Even over
    //    a zero-byte region edit, the gate refuses the reuse credit and
    //    the caller reparses the region fresh under the new pack.
    let identity = Edit::replace(0, 0, "");
    let switched = engine.incremental_edit_with_region(
        old_body,
        &old_tokens,
        ContextHash::region("json"),
        identity,
        &[],
        ContextHash::region("toml"),
    );
    println!(
        "switched reparse (json → toml): rejection = {:?}, hits = {}, reused = {} — \
         the old region tree is dropped and the region reparses fresh",
        switched.rejection, switched.stats.fast_path_hits, switched.stats.reused_tokens
    );
    if switched.rejection == Some(Rejection::RegionSwitch) {
        let toml = registry.get("toml").expect("toml registered");
        let tree = (toml.parse)(old_body).expect("toml recovers losslessly");
        let lossless =
            tree.render(&runtime_core::input::Source::from_str_unchecked(old_body)) == old_body;
        println!("fresh toml parse of the same bytes: lossless = {lossless}");
    }
}
