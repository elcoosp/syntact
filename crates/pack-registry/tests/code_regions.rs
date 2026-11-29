//! The per-region grammar switch (TDD) — roadmap §16.C.2's default
//! answer: *"full multi-language injection (markdown+code fences)
//! deferred to P3; default: per-region grammar switch with context
//! hashes."* P3 shipped without it (epic 092 never names injection) and
//! no code references it — the reconciliation verdict was `missing`.
//!
//! The seam: the host pack (Markdown) reports its fenced code regions
//! ([`packs_markdown::code_fences`]); the registry resolves each fence's
//! info string to a registered pack and parses the region body with THAT
//! pack — one subtree per region, in the region pack's own kind space
//! (collision-free by construction; the host tree keeps the fence bytes
//! as text tokens, lossless).

use std::ops::Range;
use std::sync::Arc;

use pack_registry::{CodeRegion, PackRegistry};
use runtime_core::tree::GreenNode;

const DOC: &str = "# Demo\n\n```json\n{\"name\": \"syntact\"}\n```\n\nmid\n\n```toml\nx = 1\n```\n";

#[test]
fn switches_each_registered_fence_to_its_own_parser() {
    let registry = PackRegistry::reference();
    let regions = registry
        .parse_code_regions("markdown", DOC)
        .expect("markdown hosts regions");
    assert_eq!(
        regions.len(),
        2,
        "json and toml fences switch; unknown/bare fences do not"
    );
    assert_eq!(regions[0].language, "json");
    assert_eq!(regions[0].info, "json");
    let body = &DOC[regions[0].body.start as usize..regions[0].body.end as usize];
    assert_eq!(body, "{\"name\": \"syntact\"}\n");
    assert_eq!(
        regions[0]
            .tree
            .render(&runtime_core::input::Source::from_str_unchecked(body)),
        body,
        "the region tree is the region pack's own lossless parse of the body"
    );
    assert_eq!(regions[1].language, "toml");
}

#[test]
fn region_body_ranges_tile_the_fences() {
    let registry = PackRegistry::reference();
    let regions: Vec<(Range<u32>, String)> = registry
        .parse_code_regions("markdown", DOC)
        .expect("regions")
        .into_iter()
        .map(|region: CodeRegion| (region.body, region.info))
        .collect();
    assert_eq!(regions.len(), 2);
    assert!(
        regions[0].0.end <= regions[1].0.start,
        "regions are disjoint and in document order"
    );
}

#[test]
fn unknown_fences_do_not_switch() {
    let registry = PackRegistry::reference();
    let source = "```ruby\nx = 1\n```\n```json\n{\"a\": 1}\n```\n";
    let regions = registry
        .parse_code_regions("markdown", source)
        .expect("regions");
    assert_eq!(
        regions.len(),
        1,
        "ruby is not a registered pack — its fence stays host text"
    );
    assert_eq!(regions[0].language, "json");
}

#[test]
fn unknown_host_pack_is_a_named_refusal() {
    let registry = PackRegistry::reference();
    let error = registry
        .parse_code_regions("ruby", "x")
        .expect_err("unknown hosts refuse");
    assert!(
        error.contains("ruby"),
        "the refusal names the offending host: {error}"
    );
}

#[test]
fn hosts_without_a_region_model_have_no_regions() {
    let registry = PackRegistry::reference();
    let regions = registry
        .parse_code_regions("json", "{\"a\": 1}")
        .expect("json parses");
    assert!(
        regions.is_empty(),
        "json declares no embedded regions — the switch is a no-op"
    );
}

#[test]
fn region_trees_are_the_region_packs_own_roots() {
    let registry = PackRegistry::reference();
    let regions = registry
        .parse_code_regions("markdown", DOC)
        .expect("regions");
    let tree: &Arc<GreenNode> = &regions[0].tree;
    // A JSON pack root: kind + rendered body — the region tree is NOT a
    // markdown-kind node (kind spaces never mix across the seam).
    assert_ne!(
        tree.kind,
        packs_markdown::ROOT_KIND,
        "the region tree carries the region pack's root, not the host's"
    );
}
