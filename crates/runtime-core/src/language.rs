//! # language — the `Language` trait + the `AbiTag` compatibility
//! contract (§8, §9.5, §4.3)
//!
//! The roadmap's public API sketch (§8, the "---- traits
//! (runtime-core) ----" block) names the pack-facing seam:
//!
//! ```text
//! pub trait Language: Send + Sync {
//!     const NAME: &'static str;
//!     const ABI: AbiTag;   // codegen/runtime compat contract
//!     type Green: GreenTree;
//!     fn parse(…) -> …;
//! }
//! ```
//!
//! and the versioning contract (§9.5, "Versioning & stability") pins it:
//! *"Generated crates pin `runtime-core` by semver + `AbiTag`
//! (compile-time check)."* The generated-crate anatomy (§4.3) carries the
//! same contract on its `lib.rs` row: *"Language trait impl,
//! version/ABI tags."*
//!
//! This module lands that seam on the shipped 1.0 shapes:
//!
//! - [`Language`] is the trait face of a pack: the identity
//!   ([`Language::NAME`]), the compatibility tag ([`Language::ABI`]),
//!   the parse product ([`Language::Green`]), and the parse itself —
//!   the structural `fn(&str) -> Result<Arc<GreenNode>, String>` shape
//!   every shipped pack and every consumer already drives (the §8
//!   sketch's allocator/`ParseMode` signature predates the 1.0 freeze;
//!   the sink/mode design of §7.2 and the structural `ParseFn` contract
//!   are what shipped instead — see the CHANGELOG entry for the
//!   reconciliation).
//! - [`AbiTag`] is the compat contract: the version pair of the two
//!   substrates generated code consumes — the event protocol
//!   ([`crate::events`]) and the green tree ([`crate::tree`]), both
//!   frozen at 1.0 by the semver policy. [`AbiTag::RUNTIME`] is the tag
//!   this workspace ships.
//! - [`Pinned`] is the §9.5 compile-time check: a blanket impl gives
//!   every [`Language`] impl a `const PIN: ()` that asserts
//!   [`Language::ABI`] against [`AbiTag::RUNTIME`]. A pack forces it
//!   with one item — `const _: () = <Pack as Pinned>::PIN;` — and an
//!   impl tagged with a foreign ABI refuses to compile, at build time,
//!   before any input is parsed.
//! - [`parse_fn`] is the bridge back to the structural seams (the
//!   registry's `ParseFn`, [`crate::query::ParseFn`]): the trait's parse
//!   behind a plain fn pointer, monomorphized per pack — dispatch costs
//!   exactly what the pack's own fn costs (the `pack_registry` bench
//!   pins that property for the fn-pointer seam; this bridge adds no
//!   layer).

use std::sync::Arc;

use crate::query::ParseFailure;
use crate::tree::GreenNode;

/// The codegen/runtime compatibility contract (§8's `const ABI: AbiTag`,
/// §9.5's pin): the version tags of the two runtime substrates a pack's
/// parse consumes.
///
/// Both substrates are frozen at 1.0 by the semver policy
/// (`docs/semver-policy.md`: the `Event` variants and the `GreenNode`
/// fields are frozen; changing either is a major bump). A breaking
/// change bumps the matching field and every pack re-pins — a pack
/// compiled against a foreign tag must refuse to build (the
/// [`Pinned::PIN`] check), not mis-parse.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AbiTag {
    /// The event protocol shape ([`crate::events::Event`] variants and
    /// [`crate::events::process`] validation).
    pub events: u16,
    /// The green-tree layout ([`crate::tree::GreenNode`] public fields
    /// and the interning contract).
    pub tree: u16,
}

impl AbiTag {
    /// The runtime ABI this workspace ships (both substrates frozen at
    /// 1.0 — the semver policy's freeze).
    pub const RUNTIME: Self = Self { events: 1, tree: 1 };

    /// Whether this tag matches `other` (the §9.5 relation: exact
    /// equality on both substrate tags — a pack is compatible with
    /// exactly one runtime ABI).
    #[must_use]
    pub const fn compatible_with(self, other: Self) -> bool {
        self.events == other.events && self.tree == other.tree
    }
}

/// The pack-facing seam (§8's `Language` sketch, landed on the shipped
/// 1.0 shapes): the trait face of one language pack.
///
/// The identity and the contract are compile-time ([`Self::NAME`],
/// [`Self::ABI`]); the parse is the structural entry every consumer
/// already drives — lossless on any input (recovery wraps unplaceable
/// tokens in ERROR regions), so the [`ParseFailure`] `Err` side surfaces
/// only for entries that reject the input outright.
///
/// Implement it on a zero-sized marker type per pack (the packs'
/// `Json`/`Toml`/… and the emitted crates' `Grammar`), pin it with
/// [`Pinned::PIN`], and hand it to structural consumers through
/// [`parse_fn`].
pub trait Language: Send + Sync {
    /// The pack's registry name (the `PackEntry::name` source — the
    /// canonical registry derives its roster names from these).
    const NAME: &'static str;

    /// The codegen/runtime compatibility tag: must be
    /// [`AbiTag::RUNTIME`] for the runtime this crate ships; the
    /// [`Pinned::PIN`] compile-time assert enforces it.
    const ABI: AbiTag;

    /// The parse product — every shipped pack parses to the interned
    /// green tree ([`Arc<GreenNode>`]).
    type Green;

    /// The pack's lossless parse.
    ///
    /// # Errors
    /// The pack's structural `Err` side ([`ParseFailure`]); lossless
    /// recovery makes this rare — malformed input parses with ERROR
    /// regions instead.
    fn parse(source: &str) -> Result<Self::Green, ParseFailure>;
}

/// The §9.5 compile-time check: every [`Language`] impl carries a
/// [`Self::PIN`] const that asserts [`Language::ABI`] against
/// [`AbiTag::RUNTIME`].
///
/// Force it in the implementing crate with one item:
///
/// ```text
/// const _: () = <Json as syntact::language::Pinned>::PIN;
/// ```
///
/// The const is evaluated at compile time; an impl whose
/// [`Language::ABI`] differs from [`AbiTag::RUNTIME`] fails the build
/// with the pin's message instead of shipping a parser that mis-reads
/// the runtime's event/tree layouts. This is §9.5's *"pin `runtime-core`
/// by semver + `AbiTag` (compile-time check)"*, mechanically: a pack
/// regenerated against a different runtime re-pins its tag or refuses to
/// compile.
pub trait Pinned: Language {
    /// The compile-time ABI proof: unit when the impl's tag matches the
    /// runtime, a hard build error otherwise.
    const PIN: ();
}

impl<L: Language> Pinned for L {
    const PIN: () = assert!(
        L::ABI.compatible_with(AbiTag::RUNTIME),
        "Language ABI tag does not match the runtime ABI (roadmap §9.5): \
         regenerate/re-pin the pack against this runtime-core"
    );
}

/// The structural parse entry for `L` (the `pack_registry::ParseFn` /
/// [`crate::query::ParseFn`] shape — kept structural so the kernel does
/// not depend on the registry): the trait's parse behind a plain fn
/// pointer.
///
/// Monomorphized per pack — a call through it costs exactly what the
/// pack's own fn costs (no dyn dispatch, no second engine), and the
/// bridge maps [`ParseFailure`] back to the packs' `String` contract so
/// the structural seams keep their frozen signature.
///
/// # Examples
///
/// ```text
/// let entry: fn(&str) -> Result<Arc<GreenNode>, String> =
///     runtime_core::language::parse_fn::<packs_json::Json>();
/// ```
#[must_use]
pub fn parse_fn<L>() -> crate::query::ParseFn
where
    L: Language<Green = Arc<GreenNode>>,
{
    bridge::<L>
}

/// The monomorphized bridge: trait parse in, structural contract out.
fn bridge<L: Language<Green = Arc<GreenNode>>>(source: &str) -> Result<Arc<GreenNode>, String> {
    L::parse(source).map_err(|failure| failure.message().to_owned())
}
