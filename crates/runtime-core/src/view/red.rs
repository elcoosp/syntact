//! The red layer: an RA-style refcounted zipper cursor over the green
//! tree (roadmap §7.6).
//!
//! Plan line pinned: §7.6 *"Red layer: RA-style refcounted zipper cursor
//! (parent/index/offset), created on traversal, freed at rc 0 — the
//! default and cheapest view."* The green tree
//! ([`crate::tree::GreenNode`]) is immutable and position-independent:
//! it carries no parent links, and a child's byte range only emerges
//! from a walk ([`crate::view::node_span`] recomputes it in O(subtree)
//! per query). Consumers that navigate — the pack-LSP outline squiggles
//! a marker's parent, a typed view walks pairs, an incremental tool
//! steps siblings — paid that walk per query. This module carries the
//! traversal-derived state instead: every cursor step records
//! `(parent, index, offset)`, so parent, sibling, and span queries are
//! O(1).
//!
//! # The seam
//!
//! [`RedNode::new`] anchors a cursor at a tree root; [`RedNode::child`]
//! and [`RedNode::children`] descend (one refcounted link per step —
//! the cursor is *created on traversal*), [`RedNode::parent`],
//! [`RedNode::next_sibling`], and [`RedNode::prev_sibling`] move
//! laterally, and [`RedNode::span`] reports the absolute byte range
//! from the accumulated offset. Every link is an `Arc`: a cursor holds
//! its ancestors alive, and the whole path releases at rc 0 when the
//! cursors drop — nothing is retained beyond live cursors (pinned by
//! `tests/red_cursor.rs`).
//!
//! Token leaves are not cursor nodes (they have no identity of their
//! own in the green layer — the same interned leaf is correct at every
//! occurrence); they surface per-position through [`RedNode::tokens`]
//! with ranges derived from the same accumulated offsets.
//!
//! # Why owned Arcs, not raw parent pointers
//!
//! rowan's zipper uses `NonNull` parent pointers with manual refcounting
//! to keep cursor clones cheap. The green layer here is already fully
//! `Arc`-shared, so the parent chain reuses that discipline: one
//! refcount per cursor link, no unsafe, and the kernel keeps its
//! zero-`unsafe` posture. A step allocates one link node; traversal-hot
//! consumers that only stream events forward keep using
//! [`crate::view::GreenCursor`], which allocates nothing.

use std::ops::Range;
use std::sync::Arc;

use crate::tree::{GreenChild, GreenNode};

/// A zipper cursor over a [`GreenNode`] subtree: the red-layer view the
/// §7.6 plan sentence names — parent/index/offset carried per step,
/// created on traversal, freed at rc 0.
///
/// Cloning is an `Arc` clone (the cursor shares its link chain with the
/// cursors it came from). Navigation methods return new cursors; the
/// green subtree itself is shared, so a cursor never copies tree
/// content.
#[derive(Clone)]
pub struct RedNode {
    /// The shared link chain: this node's green subtree, parent link,
    /// child-slot index, and accumulated byte offset.
    inner: Arc<Link>,
}

/// One zipper link: the traversal-derived state for a single position
/// in the tree.
struct Link {
    /// The green subtree at this position (shared with every cursor
    /// that reached it).
    green: Arc<GreenNode>,
    /// The parent cursor (`None` at the root).
    parent: Option<RedNode>,
    /// This node's slot in its parent's `children` (0 at the root —
    /// the root has no parent, so the slot is meaningless but stable).
    index: usize,
    /// The absolute byte offset where this subtree starts.
    offset: u32,
}

impl RedNode {
    /// Anchor a cursor at the root of `tree` (offset 0, no parent).
    #[must_use]
    pub fn new(tree: &Arc<GreenNode>) -> Self {
        Self {
            inner: Arc::new(Link {
                green: Arc::clone(tree),
                parent: None,
                index: 0,
                offset: 0,
            }),
        }
    }

    /// The green subtree at this position (for the green-side helpers:
    /// [`crate::view::walk`], [`crate::view::node_span`], the
    /// interning-aware comparisons).
    #[must_use]
    pub fn green(&self) -> &Arc<GreenNode> {
        &self.inner.green
    }

    /// This subtree's node kind (pack-local dense numbering; sentinels
    /// live above — [`crate::ERROR_KIND`], [`crate::MISSING_KIND`]).
    #[must_use]
    pub fn kind(&self) -> crate::NodeKind {
        self.inner.green.kind
    }

    /// This node's slot in its parent's `children` (0 at the root).
    /// The slot counts token leaves too — a token sibling sits between
    /// two node slots without being a cursor node itself.
    #[must_use]
    pub fn index(&self) -> usize {
        self.inner.index
    }

    /// The absolute byte offset where this subtree starts.
    #[must_use]
    pub fn offset(&self) -> u32 {
        self.inner.offset
    }

    /// This subtree's byte length (the green `text_len`, O(1)).
    #[must_use]
    pub fn text_len(&self) -> u32 {
        self.inner.green.text_len
    }

    /// The absolute byte range this subtree covers — O(1): the
    /// accumulated traversal offset plus the cached length (the green
    /// side recomputes this with an O(subtree) walk).
    #[must_use]
    pub fn span(&self) -> Range<u32> {
        let start = self.inner.offset;
        start..start.saturating_add(self.inner.green.text_len)
    }

    /// Whether this subtree carries an error flag (recovery landed
    /// inside — the green layer maintains it bottom-up).
    #[must_use]
    pub fn has_error(&self) -> bool {
        self.inner.green.has_error
    }

    /// Whether this node *is* an ERROR node (a recovery region wrap).
    #[must_use]
    pub fn is_error(&self) -> bool {
        self.inner.green.kind == crate::ERROR_KIND
    }

    /// Whether this node *is* a missing marker (the §7.5 zero-width
    /// synthesized leaf).
    #[must_use]
    pub fn is_missing(&self) -> bool {
        self.inner.green.kind == crate::MISSING_KIND
    }

    /// The parent cursor, or `None` at the root.
    #[must_use]
    pub fn parent(&self) -> Option<RedNode> {
        self.inner.parent.clone()
    }

    /// The node child at raw slot `i` of this node's `children` —
    /// `None` when the slot is out of range or holds a token leaf
    /// (leaves are not cursor nodes; see [`RedNode::tokens`]).
    #[must_use]
    pub fn child(&self, i: usize) -> Option<RedNode> {
        let child = self.inner.green.children.get(i)?;
        let GreenChild::Node(node) = child else {
            return None;
        };
        // The child's offset: every sibling slot before it, in bytes.
        let mut offset = self.inner.offset;
        for earlier in &self.inner.green.children[..i] {
            offset = offset.saturating_add(earlier.text_len());
        }
        Some(Self {
            inner: Arc::new(Link {
                green: Arc::clone(node),
                parent: Some(self.clone()),
                index: i,
                offset,
            }),
        })
    }

    /// Every node child, in source order (token slots are skipped —
    /// they carry no cursor identity). Each returned cursor records its
    /// raw slot in [`RedNode::index`], so [`RedNode::child`] can reach
    /// it back.
    pub fn children(&self) -> impl Iterator<Item = RedNode> + '_ {
        let total = self.inner.green.children.len();
        (0..total).filter_map(move |i| self.child(i))
    }

    /// The nearest node sibling to the right (the first node slot after
    /// this node's own), or `None` at the root or at the end.
    #[must_use]
    pub fn next_sibling(&self) -> Option<RedNode> {
        let parent = self.inner.parent.as_ref()?;
        (self.inner.index + 1..parent.inner.green.children.len()).find_map(|i| parent.child(i))
    }

    /// The nearest node sibling to the left (the last node slot before
    /// this node's own), or `None` at the root or at the start.
    #[must_use]
    pub fn prev_sibling(&self) -> Option<RedNode> {
        let parent = self.inner.parent.as_ref()?;
        (0..self.inner.index).rev().find_map(|i| parent.child(i))
    }

    /// The token leaves among this node's direct children, in source
    /// order, with their absolute byte ranges derived from the same
    /// accumulated offsets the node cursors use. Zero-width leaves
    /// (the synthesized EOF, the §7.5 missing markers) report empty
    /// ranges at their position.
    pub fn tokens(&self) -> impl Iterator<Item = (crate::TokenKind, Range<u32>)> + '_ {
        let base = self.inner.offset;
        self.inner
            .green
            .children
            .iter()
            .scan(base, |cursor, child| {
                let start = *cursor;
                *cursor = cursor.saturating_add(child.text_len());
                match child {
                    GreenChild::Token { kind, text_len } => {
                        Some(Some((*kind, start..start.saturating_add(*text_len))))
                    }
                    GreenChild::Node(_) => Some(None),
                }
            })
            .flatten()
    }

    /// A green-side [`crate::view::GreenCursor`] over this subtree —
    /// interop with the forward-only event walk (the zipper navigates,
    /// the cursor streams; both share the same green nodes).
    #[must_use]
    pub fn cursor(&self) -> crate::view::GreenCursor<'_> {
        crate::view::GreenCursor::new(&self.inner.green)
    }
}

impl std::fmt::Debug for RedNode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RedNode")
            .field("kind", &self.inner.green.kind)
            .field("span", &self.span())
            .field("text_len", &self.inner.green.text_len)
            .field("has_error", &self.inner.green.has_error)
            .field("index", &self.inner.index)
            .finish_non_exhaustive()
    }
}
