//! Green/red trees with structural sharing (roadmap §7.6, rowan lineage,
//! issue 008).
//!
//! Green nodes are immutable trees (`GreenNode`): children + trivia,
//! renderable byte-faithfully. Token leaves are **position-independent**
//! — they carry `kind` + `text_len`, and every absolute byte range is
//! derived top-down from a start offset (`render`, [`crate::view`], the
//! diff walk). That is the §7.6/ADR-004 interning substrate: with
//! positions out of the tree, equal-content nodes at different positions
//! are structurally equal, and [`NodeCache`] hash-conses them into one
//! `Arc<GreenNode>` (whole-node dedup, >3-children cutoff,
//! content-verified keys). [`TreeBuilder`] is the tree-sink side of [`crate::sink::Sink`]:
//! it consumes the packed event stream plus a source and produces one
//! root [`GreenNode`], interning every completed node it built. Trivia
//! rides [`crate::sink::TriviaRecord`]s (ADR-008) — never token events.

use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::Range;
use std::sync::Arc;

use crate::sink::{Sink, TriviaRecord};

/// Whole-node interning skips frames wider than this many children
/// (rowan's measured cost/benefit trade-off: hashing wide nodes costs
/// more than the dedup saves).
const INTERN_MAX_CHILDREN: usize = 3;

/// A green-tree child: either an interior node or a token leaf.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GreenChild {
    /// An interior node (shared via `Arc` — the structural-sharing layer;
    /// interned subtrees share one `Arc` across every occurrence).
    Node(Arc<GreenNode>),
    /// A token leaf of `text_len` source bytes. Leaves carry no offset:
    /// the byte range is derived from the walk position, so the same
    /// leaf is correct at every occurrence.
    Token {
        /// Token kind.
        kind: crate::TokenKind,
        /// Text length in bytes (zero-width leaves are allowed — the
        /// synthesized EOF leaf is the canonical one).
        text_len: u32,
    },
}

impl GreenChild {
    /// Text length contributed by this child.
    #[must_use]
    pub fn text_len(&self) -> u32 {
        match self {
            Self::Node(node) => node.text_len,
            Self::Token { text_len, .. } => *text_len,
        }
    }

    /// Whether this subtree/leaf carries an error flag.
    #[must_use]
    pub fn has_error(&self) -> bool {
        match self {
            Self::Node(node) => node.has_error,
            Self::Token { kind, .. } => *kind == crate::ERROR_KIND,
        }
    }
}

/// The unstamped parse state: a node whose parse began in no recorded
/// state (hand-built trees, tokenless regions, unstamped feeds).
pub const PARSE_STATE_NONE: u32 = u32::MAX;

/// The recovery cost one ERROR region adds (tree-sitter's
/// `ERROR_COST_PER_RECOVERY` constant — roadmap §7.6's per-node error
/// bookkeeping, the field tree-sitter's changed-range diff and reuse
/// checks consume).
pub const ERROR_COST_PER_RECOVERY: u32 = 500;

/// The cost one missing token adds (tree-sitter's
/// `ERROR_COST_PER_MISSING`, §7.6's bookkeeping).
pub const ERROR_COST_PER_MISSING: u32 = 110;

/// An immutable green node: kind, accumulated text length, children.
#[derive(Debug, Clone)]
pub struct GreenNode {
    /// Node kind.
    pub kind: crate::NodeKind,
    /// Sum of child text lengths (cached for O(1) offset math).
    pub text_len: u32,
    /// Whether this subtree contains an ERROR node/token.
    pub has_error: bool,
    /// Children in DFS order (trivia leaves interleaved per ADR-008).
    pub children: Vec<GreenChild>,
    /// The LR state this node's parse began in — the pre-shift state of
    /// its first token (roadmap §7.6's `parse_state` header field, the
    /// §7.4 stamp; ADR-005's per-node reuse contract). Derived off the
    /// descent hot path by `lr_shadow::stamp::shift_states` and applied
    /// through [`crate::sink::Sink::enter_state`] /
    /// [`crate::sink::drive_sink_with_states`]; [`PARSE_STATE_NONE`] is
    /// the unstamped sentinel. NOT part of the content identity —
    /// equality and interning ignore it (ADR-004's content sharing is
    /// unaffected): a state mismatch can only ever *reject* reuse, so a
    /// shared instance keeping the canonical state stays sound.
    pub parse_state: u32,
    /// The §7.6 error/recovery bookkeeping: the subtree's recovery cost
    /// maintained bottom-up — one [`ERROR_COST_PER_RECOVERY`] per ERROR
    /// region plus one per skipped byte, one [`ERROR_COST_PER_MISSING`]
    /// per missing token, summed over the children. Content-derived
    /// (equal subtrees carry equal costs), so equality and interning
    /// ignore it — any occurrence answers for the content.
    pub error_cost: u32,
    /// The §7.6 edit bookkeeping: whether any leaf in this subtree came
    /// from the change marks the builder ran with
    /// ([`TreeBuilder::with_changed_ranges`]) — maintained bottom-up (a
    /// node's bit is the OR over its leaves). NOT part of the content
    /// identity — equality and interning ignore it, exactly like
    /// [`Self::parse_state`]: an interned instance's canonical bit may
    /// be `true` from an edited occurrence, which only ever makes a
    /// consumer *more* conservative (a lost pruning degrades to a full
    /// comparison, never to a wrong answer). Trees built without marks
    /// carry `false` everywhere.
    pub has_changes: bool,
}

impl PartialEq for GreenNode {
    /// Content equality: `parse_state` is reuse metadata, `has_changes`
    /// edit metadata, and `error_cost` is content-derived (equal
    /// children already imply equal cost) — none of the three
    /// participates. Equal-content subtrees stay equal whatever their
    /// metadata (the interning contract, ADR-004; the metadata rides
    /// the canonical instance).
    fn eq(&self, other: &Self) -> bool {
        self.kind == other.kind
            && self.text_len == other.text_len
            && self.has_error == other.has_error
            && self.children == other.children
    }
}

impl Eq for GreenNode {}

impl GreenNode {
    /// Render byte-faithfully: concatenating every token leaf's source
    /// bytes in DFS order reproduces the source exactly.
    ///
    /// Anchored at offset 0 — the shape [`TreeBuilder`] produces (the
    /// root covers the whole source). For a subtree, use
    /// [`Self::render_from`] with the subtree's own absolute start.
    ///
    /// # Panics
    /// Never for trees built by [`TreeBuilder`] (derived ranges are
    /// in-bounds and on char boundaries); a hand-built tree whose
    /// `text_len`s overrun the source panics on slice.
    pub fn render(&self, source: &crate::input::Source<'_>) -> String {
        self.render_from(source, 0)
    }

    /// Render anchored at `start` — the byte offset this node begins at
    /// in `source` (recovered with [`crate::view::node_span`] for
    /// subtrees). Derived offsets make this correct for interned
    /// subtrees at any position: equal content renders equal bytes.
    ///
    /// # Panics
    /// Same bounds contract as [`Self::render`].
    pub fn render_from(&self, source: &crate::input::Source<'_>, start: u32) -> String {
        let mut out = String::with_capacity(self.text_len as usize);
        self.render_into(source, start, &mut out);
        out
    }

    fn render_into(&self, source: &crate::input::Source<'_>, start: u32, out: &mut String) {
        let mut cursor = start;
        for child in &self.children {
            match child {
                GreenChild::Node(node) => node.render_into(source, cursor, out),
                GreenChild::Token { text_len, .. } => {
                    let end = cursor.saturating_add(*text_len);
                    out.push_str(source.slice(cursor..end));
                }
            }
            cursor = cursor.saturating_add(child.text_len());
        }
    }

    /// Total green nodes in this subtree (this node included; interned
    /// nodes count once per logical occurrence).
    #[must_use]
    pub fn node_count(&self) -> usize {
        1 + self
            .children
            .iter()
            .filter_map(|c| match c {
                GreenChild::Node(n) => Some(n.node_count()),
                GreenChild::Token { .. } => None,
            })
            .sum::<usize>()
    }

    /// Total token leaves (trivia leaves included).
    #[must_use]
    pub fn token_count(&self) -> usize {
        self.children
            .iter()
            .map(|c| match c {
                GreenChild::Node(n) => n.token_count(),
                GreenChild::Token { .. } => 1,
            })
            .sum()
    }

    /// All token leaves as `(kind, range)` pairs in DFS order, anchored
    /// at offset 0 (the root shape [`TreeBuilder`] produces).
    #[must_use]
    pub fn token_ranges(&self) -> Vec<(crate::TokenKind, Range<u32>)> {
        self.token_ranges_from(0)
    }

    /// [`Self::token_ranges`] anchored at `start` — for a subtree whose
    /// absolute begin is known (recovered with
    /// [`crate::view::node_span`]).
    #[must_use]
    pub fn token_ranges_from(&self, start: u32) -> Vec<(crate::TokenKind, Range<u32>)> {
        let mut out = Vec::new();
        self.collect_tokens(start, &mut out);
        out
    }

    fn collect_tokens(&self, start: u32, out: &mut Vec<(crate::TokenKind, Range<u32>)>) {
        let mut cursor = start;
        for child in &self.children {
            match child {
                GreenChild::Node(node) => node.collect_tokens(cursor, out),
                GreenChild::Token { kind, text_len } => {
                    let end = cursor.saturating_add(*text_len);
                    out.push((*kind, cursor..end));
                }
            }
            cursor = cursor.saturating_add(child.text_len());
        }
    }
}

/// One child signature in a [`NodeKey`]: a `Copy` identity so the key
/// itself never heap-allocates (the dhat budgets count every block —
/// interning must not tax the parse path it accelerates).
///
/// `Node` signatures are allocation pointers: interned children are
/// canonical (same `Arc` ⇔ same content), unique children are their own
/// identity. `Token` signatures are the token's kind plus the
/// precomputed digest of its bytes (computed once per token at build
/// time — the plan's "pre-hashing"). A digest is a *candidate* identity:
/// the probe verifies the candidate's actual bytes against the cached
/// canonical's retained bytes, so a digest collision costs a dedup miss,
/// never a wrong merge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum ChildSig {
    /// An interior child identified by its `Arc` allocation.
    Node(usize),
    /// A token child identified by kind + content digest (verified
    /// byte-exactly against the canonical's retained bytes on probe).
    Token {
        /// Token kind.
        kind: crate::TokenKind,
        /// Precomputed digest of the token's source bytes (SipHash-1-3,
        /// fixed keys — deterministic across runs, per the determinism
        /// invariant).
        content_hash: u64,
    },
}

/// A whole-node identity: kind, error flag, and the child signatures in
/// order. Fixed-size `Copy`: interning candidates have at most
/// `INTERN_MAX_CHILDREN` children; unused slots are the same filler
/// value on both sides of every comparison, so they contribute nothing
/// to equality or hashing beyond consistency.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct NodeKey {
    /// Node kind.
    kind: crate::NodeKind,
    /// Error flag (an error-bearing node is never equal to a clean one).
    has_error: bool,
    /// Child signatures; slots past `n` are filler (`Node(0)`).
    children: [ChildSig; INTERN_MAX_CHILDREN],
    /// Number of meaningful slots in `children`.
    n: u8,
}

/// One cache entry. The lifecycle is two-phase: the first occurrence of
/// a shape inserts the zero-heap [`Entry::Seen`] marker (unique content —
/// the overwhelmingly common case in real code — never pays a byte of
/// retention); the SECOND occurrence promotes the entry to
/// [`Entry::Canonical`] and arms it for hits from the third occurrence
/// on. Exactness is never at risk: a canonical entry verifies probe
/// candidates byte-for-byte against its retained bytes, and the seen
/// phase shares nothing (its `Arc` is never returned to anyone).
#[derive(Debug)]
enum Entry {
    /// A shape seen once; no content retained (zero heap).
    Seen,
    /// An armed canonical: the retained bytes are the SECOND
    /// occurrence's token children (in child order, concatenated — one
    /// box per unique repeated shape), with per-token lengths. Probe
    /// candidates byte-verify against these before any `Arc` is shared.
    Canonical {
        /// The canonical subtree (shared on every verified hit).
        green: Arc<GreenNode>,
        /// Concatenated exact source bytes of the canonical's token
        /// children, in child order (probe candidates compare against
        /// this with a running cursor — equal content implies equal
        /// lengths).
        token_bytes: Box<[u8]>,
    },
}

/// Dedup counters for one build (the observability seam the bench and
/// tests read; mirrors the incremental engine's `fast_path` accounting).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CacheStats {
    /// Whole-node interning hits: builds that reused an existing `Arc`.
    pub node_dedup_hits: u64,
    /// Whole-node interning misses: builds that allocated a fresh `Arc`
    /// (inserted, or a digest-collision refusal) — cutoff-skipped frames
    /// count as neither.
    pub node_dedup_misses: u64,
}

/// Interning cache for whole green nodes (roadmap §7.6, ADR-004): the
/// hash-consing backend the tree builder consults on every completed
/// node. Equal-content subtrees map to one `Arc<GreenNode>` — the
/// structural-sharing substrate rowan measures at ~17% fewer green-node
/// allocations on repetitive files.
///
/// Entries are two-phase: the first occurrence of a shape inserts a
/// zero-heap `Seen` marker, the second promotes it to an armed canonical
/// (one retained content box), and every later occurrence byte-verifies
/// against it — so unique shapes (the common case in real code) never
/// pay a byte of retention, while repetitive shapes converge on one
/// `Arc`. Keys are fixed-size `Copy` signatures (no heap on the probe
/// path); token identities are content digests verified byte-exactly
/// against the canonical's retained bytes, so a digest collision can
/// only miss, never merge two different subtrees. Frames wider than
/// `INTERN_MAX_CHILDREN` skip the cache (rowan's measured trade-off).
/// The cache is single-parse: one `NodeCache` per parse — every pack
/// already constructs one.
///
/// The map sits in a `RefCell` because callers keep their own
/// `Arc<NodeCache>` handle (for [`Self::stats`]) while the builder
/// interns: `Arc::get_mut` would be defeated by that second handle. The
/// cache stays `!Sync` by design (single-threaded parser core — the same
/// contract the descent engine and pack reference parsers document).
#[derive(Debug, Default)]
pub struct NodeCache {
    inner: RefCell<CacheInner>,
}

/// The mutable half of [`NodeCache`] (borrowed per interning lookup).
#[derive(Debug, Default)]
struct CacheInner {
    /// Interning entries keyed by content-exact identity.
    nodes: HashMap<NodeKey, Entry>,
    /// Dedup counters.
    stats: CacheStats,
}

impl NodeCache {
    /// A fresh cache.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The build's dedup counters (hits, misses).
    #[must_use]
    pub fn stats(&self) -> CacheStats {
        self.inner.borrow().stats
    }

    /// Intern one completed node: `children` is the node's child list,
    /// `token_ranges` the staged ranges of its token children in order.
    /// Returns the canonical `Arc` — either the freshly built node
    /// (counted a miss) or the cache's verified-equal node (counted a
    /// hit; `fresh` is dropped). Frames wider than
    /// `INTERN_MAX_CHILDREN` return `fresh` untouched.
    fn intern(
        &self,
        fresh: Arc<GreenNode>,
        token_ranges: &[Range<u32>],
        source: &crate::input::Source<'_>,
    ) -> Arc<GreenNode> {
        if fresh.children.len() > INTERN_MAX_CHILDREN {
            return fresh; // cutoff: neither hit nor miss
        }
        // The signature pass: allocation-free (pointers and precomputed
        // digests only).
        let mut tokens = token_ranges.iter();
        let mut children = [ChildSig::Node(0); INTERN_MAX_CHILDREN];
        let mut n = 0u8;
        for child in &fresh.children {
            children[usize::from(n)] = match child {
                GreenChild::Node(arc) => ChildSig::Node(Arc::as_ptr(arc) as usize),
                GreenChild::Token { kind, .. } => {
                    let range = tokens.next().unwrap_or(&(0..0));
                    let bytes = source.slice(range.clone()).as_bytes();
                    let content_hash = {
                        let mut hasher = DefaultHasher::new();
                        bytes.hash(&mut hasher);
                        hasher.finish()
                    };
                    ChildSig::Token {
                        kind: *kind,
                        content_hash,
                    }
                }
            };
            n += 1;
        }
        let key = NodeKey {
            kind: fresh.kind,
            has_error: fresh.has_error,
            children,
            n,
        };
        let mut inner = self.inner.borrow_mut();
        // Digest is only a candidate: a canonical probe verifies the
        // candidate's actual bytes against the canonical's retained
        // bytes, in child order. Node children need no verification — an
        // `Arc` match is the whole subtree, transitively exact. The
        // closure owns its result so the map borrow ends before the
        // mutation below.
        let probe = inner.nodes.get(&key).map(|entry| match entry {
            // Second occurrence: arm the cache with THIS occurrence's
            // bytes and return the fresh `Arc` (the seen occurrence never
            // shared anything, so there is nothing to verify against —
            // and nothing wrong can be shared later: hits from here on
            // byte-verify against these retained bytes).
            Entry::Seen => None,
            Entry::Canonical {
                green, token_bytes, ..
            } => {
                let mut cursor = 0usize;
                let mut verified = true;
                for range in token_ranges {
                    let len = usize::try_from(range.end.saturating_sub(range.start)).unwrap_or(0);
                    let candidate = source.slice(range.clone()).as_bytes();
                    let retained = token_bytes.get(cursor..cursor + len).unwrap_or(&[][..]);
                    if candidate != retained {
                        verified = false;
                        break;
                    }
                    cursor += len;
                }
                if verified {
                    Some(Arc::clone(green))
                } else {
                    // Digest collision with a different canonical: refuse
                    // the merge (conservative miss; the entry stays
                    // authoritative).
                    None
                }
            }
        });
        match probe {
            Some(Some(green)) => {
                inner.stats.node_dedup_hits += 1;
                green
            }
            Some(None) => {
                // Seen phase (second occurrence) or a collision refusal:
                // either way this build allocates its own `Arc`.
                let was_seen = matches!(
                    inner.nodes.get(&key).map(|e| matches!(e, Entry::Seen)),
                    Some(true)
                );
                if was_seen {
                    let mut token_bytes = Vec::new();
                    for range in token_ranges {
                        token_bytes.extend_from_slice(source.slice(range.clone()).as_bytes());
                    }
                    inner.nodes.insert(
                        key,
                        Entry::Canonical {
                            green: Arc::clone(&fresh),
                            token_bytes: token_bytes.into_boxed_slice(),
                        },
                    );
                }
                inner.stats.node_dedup_misses += 1;
                fresh
            }
            None => {
                // First occurrence: the zero-heap Seen marker only.
                inner.stats.node_dedup_misses += 1;
                inner.nodes.insert(key, Entry::Seen);
                fresh
            }
        }
    }
}

/// One open builder frame: the node under construction plus the staged
/// ranges of its token children. Staging is INLINE (the dhat budgets
/// count every heap block — a staging `Vec` per token-bearing frame
/// taxed the parse path interning exists to accelerate) and live only
/// while the frame is an interning candidate: once the frame exceeds
/// `INTERN_MAX_CHILDREN` children it turns wide, stops staging, and
/// skips the cache at completion.
#[derive(Debug)]
struct OpenNode {
    /// Node kind.
    kind: crate::NodeKind,
    /// Children in emission order.
    children: Vec<GreenChild>,
    /// Staged ranges of the token children, in child order (trivia
    /// leaves included — every leaf's range stages here in lockstep
    /// while the frame is narrow). Slots past `staged` are filler.
    token_ranges: [Range<u32>; INTERN_MAX_CHILDREN],
    /// Number of staged slots (== token-children count while narrow).
    staged: u8,
    /// True once the frame exceeded the interning width: staging stops
    /// and completion skips the cache.
    wide: bool,
    /// Error flag (set by ERROR tokens and error events).
    has_error: bool,
    /// The parse state stamped on this frame (the §7.4/ADR-005 contract,
    /// via [`Sink::enter_state`]); [`PARSE_STATE_NONE`] while unstamped.
    parse_state: u32,
    /// The frame's change flag: OR of the changed leaves pushed into it.
    has_changes: bool,
}

/// The tree-building sink: consumes packed steps + trivia records and
/// produces one root [`GreenNode`], interning every completed node
/// through the [`NodeCache`].
#[derive(Debug)]
pub struct TreeBuilder<'s> {
    /// Stack of open nodes.
    stack: Vec<OpenNode>,
    /// Completed top-level nodes beyond the first (sibling roots are an
    /// error at finish; the first is held for tail interning).
    siblings: Vec<GreenChild>,
    /// The completed root awaiting its trivia tail + EOF and interning.
    pending_root: Option<OpenNode>,
    /// Trivia records to interleave at token time (ADR-008).
    trivia: Vec<TriviaRecord>,
    /// Next trivia record not yet attached.
    trivia_idx: usize,
    /// The interning cache (shared with the caller for stats).
    cache: Arc<NodeCache>,
    /// The source (token content keys and EOF synthesis).
    source: &'s crate::input::Source<'s>,
    /// The §7.6 change marks: byte ranges (new-source coordinates for a
    /// post-edit build) whose leaves the builder flags changed; the
    /// bits propagate bottom-up onto every ancestor.
    changed_ranges: Vec<std::ops::Range<u32>>,
}

impl<'s> TreeBuilder<'s> {
    /// A builder attached to a source. The cache is consumed through
    /// this stable signature: callers keep their own `Arc` handle to
    /// read the build's dedup stats.
    #[must_use]
    pub fn with_source(cache: Arc<NodeCache>, source: &'s crate::input::Source<'s>) -> Self {
        Self {
            stack: Vec::new(),
            siblings: Vec::new(),
            pending_root: None,
            trivia: Vec::new(),
            trivia_idx: 0,
            cache,
            source,
            changed_ranges: Vec::new(),
        }
    }

    /// Run the builder with §7.6 change marks: every leaf (token or
    /// trivia) whose byte range intersects one of `marks` is flagged
    /// changed, and the flag propagates bottom-up onto every ancestor
    /// ([`GreenNode::has_changes`]). Call before driving the stream.
    /// For an incremental rebuild, pass the edit's byte ranges in this
    /// build's own source coordinates — the old tree takes the edit's
    /// original range, the new tree takes the engine's changed ranges.
    pub fn with_changed_ranges(&mut self, marks: &[std::ops::Range<u32>]) {
        self.changed_ranges = marks.to_vec();
    }

    /// Whether `range` intersects any change mark (`marks` taken as a
    /// slice so callers can hoist it out of a frame borrow).
    fn is_changed_in(marks: &[std::ops::Range<u32>], range: &std::ops::Range<u32>) -> bool {
        marks
            .iter()
            .any(|mark| range.start < mark.end && mark.start < range.end)
    }

    /// Attach trivia records (call once, before driving the stream).
    pub fn attach_trivia_records(&mut self, records: &[TriviaRecord]) {
        self.trivia = records.to_vec();
        self.trivia_idx = 0;
    }

    /// Attach trivia records without cloning (builder takes ownership).
    pub fn attach_trivia_owned(&mut self, records: Vec<TriviaRecord>) {
        self.trivia = records;
        self.trivia_idx = 0;
    }

    /// Emit every trivia record that ENDS at or before `token_start` as
    /// leaves, preserving order; the leaves' ranges stage alongside (while
    /// the frame stays narrow) so the parent's key sees the trivia
    /// content.
    fn flush_trivia_before(&mut self, token_start: u32, frame: &mut OpenNode) {
        while self.trivia_idx < self.trivia.len() {
            let record = &self.trivia[self.trivia_idx];
            if record.range.end > token_start {
                break;
            }
            let range = record.range.clone();
            let kind = record.kind;
            frame.has_changes |= Self::is_changed_in(&self.changed_ranges, &range);
            frame.children.push(GreenChild::Token {
                kind,
                text_len: range.end.saturating_sub(range.start),
            });
            if !frame.wide && usize::from(frame.staged) < INTERN_MAX_CHILDREN {
                frame.token_ranges[usize::from(frame.staged)] = range;
                frame.staged += 1;
            }
            if frame.children.len() > INTERN_MAX_CHILDREN {
                frame.wide = true;
            }
            self.trivia_idx += 1;
        }
    }

    /// Complete `frame` into an `Arc`, interning through the cache
    /// unless the frame went wide (the >3-children cutoff).
    fn complete(&self, frame: OpenNode) -> Arc<GreenNode> {
        let OpenNode {
            kind,
            children,
            token_ranges,
            staged,
            wide,
            mut has_error,
            parse_state,
            mut has_changes,
        } = frame;
        // Single pass: text length, error flag, §7.6 bookkeeping (the
        // error cost sums bottom-up; the change bit ORs the leaves and
        // child nodes) in one scan (exit is the hottest sink path —
        // every node pays it once).
        let mut text_len = 0u32;
        let mut error_cost = 0u32;
        for child in &children {
            text_len = text_len.saturating_add(child.text_len());
            has_error |= child.has_error();
            match child {
                GreenChild::Node(node) => {
                    error_cost = error_cost.saturating_add(node.error_cost);
                    has_changes |= node.has_changes;
                }
                GreenChild::Token {
                    kind,
                    text_len: len,
                } => match *kind {
                    crate::ERROR_KIND => {
                        error_cost = error_cost
                            .saturating_add(ERROR_COST_PER_RECOVERY)
                            .saturating_add(*len);
                        has_changes = true;
                    }
                    crate::MISSING_KIND => {
                        error_cost = error_cost.saturating_add(ERROR_COST_PER_MISSING);
                        has_changes = true;
                    }
                    _ => {}
                },
            }
        }
        // An ERROR region's own recovery cost (its children already
        // carry their skipped-byte costs).
        if kind == crate::ERROR_KIND {
            error_cost = error_cost.saturating_add(ERROR_COST_PER_RECOVERY);
        }
        let fresh = Arc::new(GreenNode {
            kind,
            text_len,
            has_error,
            children,
            parse_state,
            error_cost,
            has_changes,
        });
        if wide || fresh.children.len() > INTERN_MAX_CHILDREN {
            return fresh; // cutoff: neither hit nor miss
        }
        self.cache
            .intern(fresh, &token_ranges[..usize::from(staged)], self.source)
    }

    /// Finish: synthesize the EOF token (zero-width at the source end;
    /// excluded from render by its empty range but visible in token
    /// tables), append the pending root's trivia tail, intern the whole
    /// root, and require exactly one root.
    ///
    /// The root interns at finish — not at its `exit` — so the trivia
    /// tail and EOF leaf participate in its content key: two parses with
    /// equal roots but different trailing trivia never share.
    ///
    /// # Errors
    /// When the builder is not exactly-one-rooted: no root at all,
    /// multiple sibling roots (a parser bug — packs wrap documents in
    /// an implicit ROOT), or nodes still open (an unterminated enter
    /// stack is reported here, not at the drive level).
    ///
    /// # Panics
    /// Never in practice: the root `Arc` is freshly built and uniquely
    /// owned at this point; the `expect` documents that invariant.
    pub fn finish(mut self) -> Result<Arc<GreenNode>, String> {
        let source_end = u32::try_from(self.source.len()).unwrap_or(u32::MAX);
        let Some(mut root) = self.pending_root.take() else {
            return Err("no root node: drive at least one Start before finish".to_owned());
        };
        // Trivia after the last token stages onto the root frame.
        self.flush_trivia_before(source_end, &mut root);
        // EOF token (zero-width at the source end; excluded from render by
        // its empty range but visible in token tables).
        root.children.push(GreenChild::Token {
            kind: crate::EOF_KIND,
            text_len: 0,
        });
        if !root.wide && usize::from(root.staged) < INTERN_MAX_CHILDREN {
            root.token_ranges[usize::from(root.staged)] = source_end..source_end;
            root.staged += 1;
        }
        if root.children.len() > INTERN_MAX_CHILDREN {
            root.wide = true;
        }

        if !self.siblings.is_empty() {
            return Err(format!(
                "{} sibling roots: the parser must emit one root",
                self.siblings.len() + 1
            ));
        }
        if !self.stack.is_empty() {
            return Err(format!("{} node(s) still open at finish", self.stack.len()));
        }
        Ok(self.complete(root))
    }
}

impl Sink for TreeBuilder<'_> {
    fn enter(&mut self, kind: crate::NodeKind) {
        self.stack.push(OpenNode {
            kind,
            children: Vec::new(),
            token_ranges: std::array::from_fn(|_| 0..0),
            staged: 0,
            wide: false,
            has_error: false,
            parse_state: PARSE_STATE_NONE,
            has_changes: false,
        });
    }

    fn enter_state(&mut self, parse_state: u32) {
        // The drive calls this exactly once per enter, with the state the
        // node's parse began in (§7.4/ADR-005). An empty stack is the
        // same defensive tolerance `exit` extends to invalid streams.
        if let Some(frame) = self.stack.last_mut() {
            frame.parse_state = parse_state;
        }
    }

    fn exit(&mut self) {
        let Some(frame) = self.stack.pop() else {
            return; // drive_sink validates; never underflow a valid stream
        };
        if !self.stack.is_empty() {
            let node = self.complete(frame);
            // Node children stage no range — `build_key` pulls a staged
            // range only for token children.
            if let Some(parent) = self.stack.last_mut() {
                parent.children.push(GreenChild::Node(node));
            }
        } else if self.pending_root.is_none() {
            // The first top-level node is stashed RAW: its completion —
            // tail, EOF, interning — happens at finish, so the tail
            // participates in its content key.
            self.pending_root = Some(frame);
        } else {
            // Further siblings are detected at `finish` (the parser
            // contract is exactly one root).
            let node = self.complete(frame);
            self.siblings.push(GreenChild::Node(node));
        }
    }

    fn token(&mut self, kind: crate::TokenKind, range: Range<u32>, _n_raw: u8) {
        // Field-disjoint borrows: `frame` holds `self.stack`, the trivia
        // scan touches `self.trivia`/`self.trivia_idx` — no `mem::take`
        // dance (the out-and-back Vec move per token showed up in phase
        // attribution).
        // The change marks hoisted out of the frame borrow (one edit is
        // a handful of ranges; the clone is noise).
        let marks = self.changed_ranges.clone();
        let Some(frame) = self.stack.last_mut() else {
            return; // token outside any node: drive_sink contract violation
        };
        // ADR-008 contract: the pack emits CLEAN token ranges (trivia
        // excluded) and TriviaRecords cover every gap — so each pending
        // record ends at or before the next token's start, and flushing
        // before the leaf preserves byte order exactly.
        let mut idx = self.trivia_idx;
        while idx < self.trivia.len() && self.trivia[idx].range.end <= range.start {
            let record = &self.trivia[idx];
            let tr = record.range.clone();
            let tk = record.kind;
            frame.has_changes |= Self::is_changed_in(&marks, &tr);
            frame.children.push(GreenChild::Token {
                kind: tk,
                text_len: tr.end.saturating_sub(tr.start),
            });
            if !frame.wide && usize::from(frame.staged) < INTERN_MAX_CHILDREN {
                frame.token_ranges[usize::from(frame.staged)] = tr;
                frame.staged += 1;
            }
            if frame.children.len() > INTERN_MAX_CHILDREN {
                frame.wide = true;
            }
            idx += 1;
        }
        self.trivia_idx = idx;
        frame.has_changes |= Self::is_changed_in(&marks, &range);
        if kind == crate::ERROR_KIND {
            frame.has_error = true;
        }
        let text_len = range.end.saturating_sub(range.start);
        frame.children.push(GreenChild::Token { kind, text_len });
        if !frame.wide && usize::from(frame.staged) < INTERN_MAX_CHILDREN {
            frame.token_ranges[usize::from(frame.staged)] = range;
            frame.staged += 1;
        }
        if frame.children.len() > INTERN_MAX_CHILDREN {
            frame.wide = true;
        }
    }

    fn error(&mut self, _diag: u32) {
        if let Some(frame) = self.stack.last_mut() {
            frame.has_error = true;
        }
    }
}

#[cfg(test)]
mod tree_tests {
    use std::sync::Arc;

    use crate::events::{Output, Step};
    use crate::input::Source;
    use crate::sink::{TriviaRecord, drive_sink};
    use crate::tree::{GreenChild, GreenNode, NodeCache, TreeBuilder};

    fn pack(steps: &[Step]) -> Output {
        let mut stream = Vec::new();
        for step in steps {
            match *step {
                Step::Enter { kind } => stream.push(Output::pack_enter(kind)),
                Step::Exit => stream.push(Output::pack_exit()),
                Step::Token { kind, n_raw } => stream.push(Output::pack_token(kind, n_raw)),
                Step::Error { diag } => stream.push(Output::pack_error(diag)),
            }
        }
        Output { stream }
    }

    /// Build the tree for `10 { tok(0..2) 11 { tok(3..5) } }` over a 5-byte
    /// source, with optional trivia records. The default call uses clean
    /// token ranges `0..2` and `3..5` (byte 2 is the inter-token gap).
    fn build(trivia: &[TriviaRecord]) -> Arc<GreenNode> {
        let output = pack(&[
            Step::Enter { kind: 10 },
            Step::Token { kind: 1, n_raw: 1 },
            Step::Enter { kind: 11 },
            Step::Token { kind: 2, n_raw: 2 },
            Step::Exit,
            Step::Exit,
        ]);
        let first: std::ops::Range<u32> = 0..2;
        let second: std::ops::Range<u32> = 3..5;
        let ranges = [first, second];
        let src = Source::from_str_unchecked("abcde");
        let cache = Arc::new(NodeCache::new());
        let mut builder = TreeBuilder::with_source(cache, &src);
        builder.attach_trivia_records(trivia);
        drive_sink(&output, &ranges, &mut builder).expect("drives");
        builder.finish().expect("single root")
    }

    #[test]
    fn render_is_byte_faithful() {
        // The gap (byte 2) must be covered by a trivia record for the
        // render to reproduce the source byte-for-byte.
        let tree = build(&[TriviaRecord {
            kind: 14,
            range: 2..3,
            trailing: true,
        }]);
        assert_eq!(tree.render(&Source::from_str_unchecked("abcde")), "abcde");
        assert_eq!(tree.text_len, 5);
        assert_eq!(tree.node_count(), 2); // node10 + node11 (no external ROOT here)
        assert_eq!(tree.token_count(), 4); // 2 tokens + trivia + EOF
    }

    #[test]
    fn trivia_leaves_interleave_in_dfs_order() {
        // Records cover the GAP between the two clean tokens (ADR-008:
        // clean token ranges + gap-covering trivia records).
        let tree = build(&[TriviaRecord {
            kind: 14,
            range: 2..3,
            trailing: true,
        }]);
        let tokens = tree.token_ranges();
        let kinds: Vec<u16> = tokens.iter().map(|(k, _)| *k).collect();
        assert_eq!(kinds, vec![1, 14, 2, crate::EOF_KIND]);
        // Ranges are derived: trivia lands at its own offset, EOF is
        // zero-width at the source end.
        let spans: Vec<std::ops::Range<u32>> = tokens.into_iter().map(|(_, r)| r).collect();
        assert_eq!(
            spans,
            vec![0..2, 2..3, 3..5, 5..5],
            "derived per-leaf ranges, EOF zero-width at the end"
        );
        // Render is byte-faithful: token + trivia + token + EOF(zero-width)
        // reproduce every byte exactly once.
        assert_eq!(tree.render(&Source::from_str_unchecked("abcde")), "abcde");
    }

    #[test]
    fn unbalanced_streams_error_at_finish() {
        // Two roots (sibling tops) → error at finish.
        let output = pack(&[
            Step::Enter { kind: 1 },
            Step::Token { kind: 1, n_raw: 1 },
            Step::Exit,
            Step::Enter { kind: 2 },
            Step::Exit,
        ]);
        let src = Source::from_str_unchecked("xy");
        let cache = Arc::new(NodeCache::new());
        let mut builder = TreeBuilder::with_source(cache, &src);
        drive_sink(&output, &[], &mut builder).expect("drives");
        let err = builder.finish().expect_err("two roots must be an error");
        assert!(err.contains("sibling roots"), "{err}");
    }

    #[test]
    fn empty_drive_finishes_with_root_only() {
        let output = pack(&[Step::Enter { kind: 7 }, Step::Exit]);
        let src = Source::from_str_unchecked("");
        let cache = Arc::new(NodeCache::new());
        let mut builder = TreeBuilder::with_source(cache, &src);
        drive_sink(&output, &[], &mut builder).expect("drives");
        let tree = builder.finish().expect("one root");
        assert_eq!(tree.kind, 7);
        assert_eq!(tree.token_count(), 1, "just the synthesized EOF");
        assert_eq!(tree.render(&Source::from_str_unchecked("")), "");
    }

    #[test]
    fn error_flags_propagate_bottom_up() {
        let output = pack(&[
            Step::Enter { kind: 1 },
            Step::Enter { kind: 2 },
            Step::Token {
                kind: crate::ERROR_KIND,
                n_raw: 1,
            },
            Step::Exit,
            Step::Exit,
        ]);
        let err_span: std::ops::Range<u32> = 0..1;
        let error_range = [err_span];
        let src = Source::from_str_unchecked("x");
        let cache = Arc::new(NodeCache::new());
        let mut builder = TreeBuilder::with_source(cache, &src);
        drive_sink(&output, &error_range, &mut builder).expect("drives");
        let tree = builder.finish().expect("one root");
        assert!(tree.has_error, "error flag propagates to the root");
        // A clean sibling of the error token is not marked.
        let clean = build(&[]);
        assert!(!clean.has_error);
    }

    #[test]
    fn identical_siblings_share_the_armed_canonical() {
        // Three equal 2-token children under one root: occurrence 1 arms
        // the Seen marker (miss), occurrence 2 promotes (miss — its own
        // Arc becomes canonical), occurrence 3 hits the canonical (the
        // §7.6 dedup, unit-level).
        let output = pack(&[
            Step::Enter { kind: 0 },
            Step::Enter { kind: 1 },
            Step::Token { kind: 5, n_raw: 1 },
            Step::Token { kind: 6, n_raw: 1 },
            Step::Exit,
            Step::Enter { kind: 1 },
            Step::Token { kind: 5, n_raw: 1 },
            Step::Token { kind: 6, n_raw: 1 },
            Step::Exit,
            Step::Enter { kind: 1 },
            Step::Token { kind: 5, n_raw: 1 },
            Step::Token { kind: 6, n_raw: 1 },
            Step::Exit,
            Step::Exit,
        ]);
        let ranges = [0..1, 1..2, 2..3, 3..4, 4..5, 5..6];
        let src = Source::from_str_unchecked("ababab");
        let cache = Arc::new(NodeCache::new());
        let mut builder = TreeBuilder::with_source(Arc::clone(&cache), &src);
        drive_sink(&output, &ranges, &mut builder).expect("drives");
        let tree = builder.finish().expect("one root");
        assert_eq!(cache.stats().node_dedup_hits, 1, "occurrence 3 hits");
        let Some(GreenChild::Node(second)) = tree.children.get(1) else {
            panic!("second child is a node");
        };
        let Some(GreenChild::Node(third)) = tree.children.get(2) else {
            panic!("third child is a node");
        };
        assert!(
            Arc::ptr_eq(second, third),
            "occurrences 2+3 share the canonical Arc"
        );
        assert_eq!(tree.render(&src), "ababab");
    }

    #[test]
    fn error_cost_sums_bottom_up() {
        // Roadmap §7.6: "Error/recovery bookkeeping per node:
        // `error_cost: u32` and `has_changes` bit maintained bottom-up —
        // exactly the fields tree-sitter's changed-range diff and reuse
        // checks consume." An ERROR token contributes the recovery cost
        // plus one per skipped byte; the parent sums its children.
        let output = pack(&[
            Step::Enter { kind: 10 },
            Step::Token { kind: 1, n_raw: 1 },
            Step::Error { diag: 0 },
            Step::Token {
                kind: crate::ERROR_KIND,
                n_raw: 1,
            },
            Step::Exit,
        ]);
        let ranges = [0_u32..1, 1..3];
        let src = Source::from_str_unchecked("abc");
        let cache = Arc::new(NodeCache::new());
        let mut builder = TreeBuilder::with_source(cache, &src);
        drive_sink(&output, &ranges, &mut builder).expect("drives");
        let tree = builder.finish().expect("single root");
        // The clean token costs 0; the ERROR token 500 + 2 skipped bytes;
        // the parent (the root node, kind 10) sums to 502.
        assert_eq!(tree.error_cost, crate::tree::ERROR_COST_PER_RECOVERY + 2);
        assert!(tree.has_error);
    }

    #[test]
    fn missing_token_carries_the_missing_cost() {
        let output = pack(&[
            Step::Enter { kind: 10 },
            Step::Token {
                kind: crate::MISSING_KIND,
                n_raw: 1,
            },
            Step::Exit,
        ]);
        let ranges = [0_u32..0, 0..0];
        let src = Source::from_str_unchecked("");
        let cache = Arc::new(NodeCache::new());
        let mut builder = TreeBuilder::with_source(cache, &src);
        drive_sink(&output, &ranges, &mut builder).expect("drives");
        let tree = builder.finish().expect("single root");
        assert_eq!(tree.error_cost, crate::tree::ERROR_COST_PER_MISSING);
    }

    #[test]
    fn changed_ranges_mark_leaves_bottom_up() {
        // The builder's change marks: a leaf whose byte range intersects
        // a changed range is changed; every ancestor's bit is the OR of
        // its descendants (the §7.6 bottom-up maintenance).
        let output = pack(&[
            Step::Enter { kind: 10 },
            Step::Token { kind: 1, n_raw: 1 },
            Step::Enter { kind: 11 },
            Step::Token { kind: 2, n_raw: 2 },
            Step::Exit,
            Step::Exit,
        ]);
        let ranges = [0_u32..2, 3..5];
        let src = Source::from_str_unchecked("abcde");
        let cache = Arc::new(NodeCache::new());
        let mut builder = TreeBuilder::with_source(cache, &src);
        builder.with_changed_ranges(&[3..5, 100..200]);
        drive_sink(&output, &ranges, &mut builder).expect("drives");
        let tree = builder.finish().expect("single root");
        assert!(tree.has_changes, "the root sums the changed leaf");
        // The first child is a clean token leaf (its status is its
        // parent's OR); the inner NODE wrapping the changed leaf 3..5
        // carries the bit itself.
        assert!(matches!(tree.children[0], GreenChild::Token { .. }));
        let GreenChild::Node(inner) = &tree.children[1] else {
            panic!("second child is the inner node");
        };
        assert!(inner.has_changes, "the node wrapping the changed leaf");
        // A build without marks leaves every bit false.
        let cache = Arc::new(NodeCache::new());
        let mut clean_builder = TreeBuilder::with_source(cache, &src);
        drive_sink(&output, &ranges, &mut clean_builder).expect("drives");
        let clean = clean_builder.finish().expect("single root");
        assert!(!clean.has_changes, "no marks, no change bits");
    }
}
