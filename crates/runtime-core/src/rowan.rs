//! The rowan-compatible view (roadmap §7.6): converts our interned
//! green tree into a rowan [`rowan::GreenNode`] — rowan's
//! `ThinArc`-based representation (header + contiguous child slice in
//! one allocation), the shape the rowan ecosystem consumes. Plan line:
//! "a `ThinArc`-based rowan-compatible view is provided for ecosystem
//! compatibility".
//!
//! # The mapping
//!
//! - Node kinds map 1:1 by raw value ([`crate::NodeKind`] ↔
//!   `rowan::SyntaxKind`); the sentinels ([`crate::ERROR_KIND`],
//!   [`crate::EOF_KIND`], [`crate::MISSING_KIND`]) ride verbatim —
//!   rowan has no error concept, so consumers interpret sentinels.
//! - Token text is sliced from the source at **derived** offsets: our
//!   leaves carry `text_len`, so an interned subtree converts at every
//!   occurrence with that occurrence's own text (the interning
//!   contract of [`crate::tree::NodeCache`] survives conversion).
//! - Trivia leaves are ordinary rowan tokens (rowan has no trivia
//!   concept — the biome ADR-008 discipline is a runtime-core shape,
//!   not a rowan one); the converted tree renders byte-faithfully.
//!
//! The conversion is the ADR-012 thin wrapper: the kernel itself stays
//! rowan-free (this module is opt-in behind the crate's `rowan`
//! feature), and this module is the only place the two representations
//! meet.
//!
//! # Examples
//!
//! ```
//! use runtime_core::input::Source;
//! use runtime_core::rowan::to_rowan;
//!
//! let source = r#"{"a": 1}"#;
//! let tree = packs_json::parse(source).expect("lossless parse");
//! let src = Source::from_str_unchecked(source);
//! let green = to_rowan(&tree, &src);
//! assert_eq!(green.to_string(), source);
//! ```

use crate::input::Source;
use crate::tree::{GreenChild, GreenNode};

/// Convert `root` into a rowan [`rowan::GreenNode`], anchored at offset
/// 0 — the [`crate::tree::TreeBuilder`] root shape (a subtree's anchor
/// is recoverable with [`crate::view::node_span`]; pass the root and
/// slice from the anchor if you need subtree conversion).
///
/// Kinds map by raw u16 value; token text is sliced from `source` at
/// the derived per-occurrence offsets, so the result renders
/// byte-faithfully and is safe under interning.
#[must_use]
pub fn to_rowan(root: &GreenNode, source: &Source<'_>) -> rowan::GreenNode {
    let mut builder = rowan::GreenNodeBuilder::default();
    build(root, source, 0, &mut builder);
    builder.finish()
}

/// Recursive builder driver: descend with the running cursor, slicing
/// token text at derived offsets.
fn build(node: &GreenNode, source: &Source<'_>, start: u32, builder: &mut rowan::GreenNodeBuilder) {
    builder.start_node(rowan::SyntaxKind(node.kind));
    let mut cursor = start;
    for child in &node.children {
        match child {
            GreenChild::Node(inner) => build(inner, source, cursor, builder),
            GreenChild::Token { kind, text_len } => {
                let end = cursor.saturating_add(*text_len);
                builder.token(rowan::SyntaxKind(*kind), source.slice(cursor..end));
            }
        }
        cursor = cursor.saturating_add(child.text_len());
    }
    builder.finish_node();
}
