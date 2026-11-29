//! Example: the §16.C.2 per-region grammar switch — embedded-language
//! injection over Markdown code fences.
//!
//! The reconciliation verdict was `missing`: §16.C.2's default answer
//! ("per-region grammar switch with context hashes") was never resolved
//! and no code referenced injection. This example drives the new seam
//! (`pack_registry::parse_code_regions`): the markdown host reports its
//! fenced regions, the registry resolves each info string to a
//! registered pack, and every region gets its own lossless tree in the
//! region pack's own kind space.
//!
//! Run: `cargo run -p cli --example code_regions`

fn main() {
    let registry = pack_registry::PackRegistry::reference();
    let doc = "# Demo\n\n```json\n{\"name\": \"syntact\", \"n\": [1, 2]}\n```\n\nmid\n\n```toml\nkey = \"value\"\n```\n\nclose\n";
    let regions = registry
        .parse_code_regions("markdown", doc)
        .expect("markdown hosts regions");
    println!("host: markdown, regions: {}", regions.len());
    for region in &regions {
        let body = &doc[region.body.start as usize..region.body.end as usize];
        let rendered = region
            .tree
            .render(&runtime_core::input::Source::from_str_unchecked(body));
        println!(
            "  {} fence ({}..{}): tree lossless = {}",
            region.language,
            region.body.start,
            region.body.end,
            rendered == body
        );
    }
    // The json region's own tree: nodes in the JSON pack's kind space.
    if let Some(json) = regions.iter().find(|region| region.language == "json") {
        println!(
            "json region root kind: {} (json pack root, not the host's)",
            json.tree.kind
        );
    }
}
