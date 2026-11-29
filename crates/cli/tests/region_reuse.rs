//! The region-switch reuse key, end-to-end (TDD): the registry's
//! per-region grammar switch (§16.C.2) feeding the incremental engine's
//! region gate — the context-hash half the switch's CHANGELOG entry
//! named "remains future work".
//!
//! Plan lines pinned (docs/architecture-and-roadmap.md):
//! - §16.C.2: "default: per-region grammar switch with context hashes" —
//!   the switch resolves each Markdown fence to a pack; the region's
//!   reuse must be keyed on that resolution;
//! - §2.8 (lezer): "strict mode refuses reuse when hashes differ";
//! - §7.7 step 4: "context hash matches (lezer) when grammar declares
//!   `context_key`".
//!
//! The consumer flow this pins: parse the OLD host's regions, apply the
//! host edit, re-run the switch on the NEW host, pair the region
//! reports in document order, and drive every region's token stream
//! through `Engine::incremental_edit_with_region` with the pair's keys
//! ([`incremental::ContextHash::region`] of the resolved pack). A pack
//! switch refuses the reuse credit — even over a zero-byte edit — and
//! the caller reparses the region fresh under its new pack; equal keys
//! reuse the stream exactly like the plain edit.

use incremental::engine::ParseLexer;
use incremental::{ContextHash, Edit, Engine, Lexer, Rejection};
use pack_registry::{CodeRegion, PackRegistry};

const OLD_DOC: &str = "# Demo\n\n```json\n{\"name\": \"syntact\", \"n\": 42}\n```\n\ntail\n";
const NEW_DOC: &str = "# Demo\n\n```toml\n{\"name\": \"syntact\", \"n\": 42}\n```\n\ntail\n";

/// The regions of a host document, in document order.
fn regions_of(registry: &PackRegistry, doc: &str) -> Vec<CodeRegion> {
    registry
        .parse_code_regions("markdown", doc)
        .expect("markdown hosts regions")
}

/// A region's token stream: the region pack's own event side table.
fn region_tokens(
    registry: &PackRegistry,
    region: &CodeRegion,
    doc: &str,
) -> Vec<(u16, std::ops::Range<u32>)> {
    let body = region_body(region, doc);
    let entry = registry.get(region.language).expect("switched pack");
    let lexer = ParseLexer {
        parse: move |src| (entry.parse_events)(src).1,
    };
    lexer.lex(&body)
}

/// A region's body text.
fn region_body(region: &CodeRegion, doc: &str) -> String {
    doc[region.body.start as usize..region.body.end as usize].to_string()
}

#[test]
fn pack_switch_refuses_region_reuse_even_over_a_zero_byte_edit() {
    let registry = PackRegistry::reference();
    let old_regions = regions_of(&registry, OLD_DOC);
    assert_eq!(old_regions.len(), 1);
    assert_eq!(old_regions[0].language, "json");
    let engine = Engine {
        lexer: &ParseLexer {
            parse: |src| {
                let entry = registry.get("json").expect("json registered");
                (entry.parse_events)(src).1
            },
        },
    };
    let old_body = region_body(&old_regions[0], OLD_DOC);
    let old_tokens = region_tokens(&registry, &old_regions[0], OLD_DOC);

    // The host edit retyped the fence info `json` → `toml`: the region's
    // BODY bytes are untouched (a zero-byte region edit), but the switch
    // resolves the fence to a different pack — a different kind space.
    let new_regions = regions_of(&registry, NEW_DOC);
    assert_eq!(new_regions.len(), 1);
    assert_eq!(new_regions[0].language, "toml");

    let identity = Edit::replace(0, 0, "");
    let outcome = engine.incremental_edit_with_region(
        &old_body,
        &old_tokens,
        ContextHash::region(old_regions[0].language),
        identity,
        &[],
        ContextHash::region(new_regions[0].language),
    );
    assert_eq!(
        outcome.rejection,
        Some(Rejection::RegionSwitch),
        "no byte changed, but the pack did — the kind space changed and \
         reuse across it is refused"
    );
    assert_eq!(outcome.stats.fast_path_hits, 0);
    assert_eq!(outcome.stats.reused_tokens, 0);

    // The caller's response to the refusal: parse the region fresh under
    // its NEW pack (its own kind space, lossless over the same bytes).
    let new_body = region_body(&new_regions[0], NEW_DOC);
    let tree = (registry.get("toml").expect("toml registered").parse)(&new_body)
        .expect("toml recovers losslessly over json bytes");
    assert_eq!(
        tree.render(&runtime_core::input::Source::from_str_unchecked(&new_body)),
        new_body,
        "the fresh region parse stays lossless under the new pack"
    );
}

#[test]
fn equal_region_keys_reuse_the_stream_like_the_plain_edit() {
    let registry = PackRegistry::reference();
    let old_regions = regions_of(&registry, OLD_DOC);
    let body_start = old_regions[0].body.start as usize;
    // A host edit INSIDE the region body (42 → 43), translated into the
    // region-local coordinate space.
    let host_needle = "42";
    let host_start = OLD_DOC.find(host_needle).expect("fixture number");
    let host_edit = Edit::replace(host_start, host_start + host_needle.len(), "43");
    let new_doc = host_edit.apply(OLD_DOC);
    let local_edit = Edit::replace(
        host_start - body_start,
        host_start - body_start + host_needle.len(),
        "43",
    );

    let new_regions = regions_of(&registry, &new_doc);
    assert_eq!(new_regions.len(), 1);
    assert_eq!(new_regions[0].language, "json", "the switch kept the pack");

    let entry = registry.get("json").expect("json registered");
    let engine = Engine {
        lexer: &ParseLexer {
            parse: move |src| (entry.parse_events)(src).1,
        },
    };
    let old_tokens = region_tokens(&registry, &old_regions[0], OLD_DOC);
    let old_body = region_body(&old_regions[0], OLD_DOC);

    let outcome = engine.incremental_edit_with_region(
        &old_body,
        &old_tokens,
        ContextHash::region("json"),
        local_edit.clone(),
        &[],
        ContextHash::region(new_regions[0].language),
    );
    let plain = engine.incremental_edit_with_brackets(&old_body, &old_tokens, local_edit, &[]);
    let new_body = region_body(&new_regions[0], &new_doc);
    assert_eq!(
        outcome, plain,
        "the same pack on both walks behaves exactly like the plain edit \
         (the fast path may still reject an out-of-context fragment — \
         the fallback is the engine's own discipline)"
    );
    assert_eq!(
        outcome.tokens,
        engine.lexer.lex(&new_body),
        "the spliced stream equals a fresh lex of the edited body"
    );
}

#[test]
fn unpaired_regions_reparses_fresh_without_a_gate_call() {
    // A fence ADDED between the walks: the region reports differ in
    // count — the conservative consumer reparses every unpaired region
    // fresh instead of mispairing streams across kind spaces.
    let registry = PackRegistry::reference();
    let with_second = "# Demo\n\n```json\n{\"a\": 1}\n```\n\n```toml\nx = 1\n```\n";
    let old_regions = regions_of(&registry, OLD_DOC);
    let new_regions = regions_of(&registry, with_second);
    assert_eq!(old_regions.len(), 1);
    assert_eq!(new_regions.len(), 2);
    // Index pairing pairs json ↔ json; the appended toml region has no
    // old partner — it is parsed fresh (never gate-called with a
    // borrowed stream).
    assert_eq!(new_regions[0].language, old_regions[0].language);
    assert_eq!(new_regions[1].language, "toml");
    let tree =
        (registry.get("toml").expect("toml registered").parse)("x = 1\n").expect("toml parses");
    assert_eq!(
        tree.render(&runtime_core::input::Source::from_str_unchecked("x = 1\n")),
        "x = 1\n"
    );
}
