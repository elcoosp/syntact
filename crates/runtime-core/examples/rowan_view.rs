//! Example: the §7.6 rowan-compatible view ([`runtime_core::rowan`]).
//!
//! Our interned green tree converts into a rowan `GreenNode` — the
//! `ThinArc` representation the rowan ecosystem consumes. Kinds map by
//! raw u16 value and the text is sliced from the source at derived
//! per-occurrence offsets, so the converted tree renders
//! byte-faithfully even where the source subtrees are shared (the
//! interning contract survives conversion).
//!
//! Run: `cargo run -p runtime-core --features rowan --example rowan_view`

#[cfg(not(feature = "rowan"))]
fn main() {
    println!(
        "rowan_view is a feature demo; run with --features rowan \
         (cargo run -p runtime-core --features rowan --example rowan_view)"
    );
}

#[cfg(feature = "rowan")]
/// Collect every kind in the converted tree (green-layer DFS).
fn kinds(node: &rowan::GreenNodeData, out: &mut Vec<u16>) {
    out.push(node.kind().0);
    for child in node.children() {
        match child {
            rowan::NodeOrToken::Node(inner) => kinds(inner, out),
            rowan::NodeOrToken::Token(token) => out.push(token.kind().0),
        }
    }
}

#[cfg(feature = "rowan")]
fn main() {
    use runtime_core::input::Source;
    use runtime_core::rowan::to_rowan;

    let source = r#"{"name": "syntact", "tags": ["a", "b"]}"#;
    let tree = packs_json::parse(source).expect("lossless parse");
    let src = Source::from_str_unchecked(source);

    // The ecosystem representation: a rowan GreenNode (`ThinArc` layout).
    let green = to_rowan(&tree, &src);
    println!("rowan text: {green}");
    println!("root kind: {} (raw {})", green.kind().0, green.kind().0);

    let mut all_kinds = Vec::new();
    kinds(&green, &mut all_kinds);
    println!("{} kinds in DFS order: {all_kinds:?}", all_kinds.len());
}
