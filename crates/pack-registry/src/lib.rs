//! # pack-registry — the canonical registry of the shipped packs (issue 046)
//!
//! One registration of the ten language packs, three lookup axes, and
//! the pack entry points as first-class values. Before this crate the
//! same roster was registered three times in three shapes: the pack LSP
//! kept a `PackRegistry` (10 packs), the playground server kept its own
//! `Registry` (7 packs — ini/csv/markdown were unreachable), and the CLI
//! hardcoded `json`/`toml` plus JSON-only check/conformance. Consumers
//! now share this single seam:
//!
//! - [`PackEntry`] carries the pack identity (`name`, `language_id`,
//!   `extensions`) plus the uniform entry points every shipped pack
//!   exposes (`parse`, `parse_events`, `error_message`).
//! - [`PackRegistry`] resolves packs by name, LSP `languageId`, file
//!   extension, or document URI — the same deterministic
//!   registration-order contract the LSP shipped (issue 042).
//!
//! The registry is data, not behavior: entry points are function
//! pointers into the packs' own reference parsers, so dispatch adds no
//! layer (the `pack_registry` bench pins lookup and dispatch costs).
//! The LSP re-exports these types under `lsp::pack::registry` to keep
//! its public API stable, and the CLI routes `packs`, `check`,
//! `conformance`, and `trace` through the same reference registry.

use std::ops::Range;
use std::sync::Arc;

use runtime_core::events::Event;
use runtime_core::language::{Language, parse_fn};
use runtime_core::tree::GreenNode;

/// A pack's lossless parse entry point (every shipped pack exposes
/// `parse(&str) -> Result<Arc<GreenNode>, String>`; recovery keeps it
/// lossless, so the `Err` side is structural only).
pub type ParseFn = fn(&str) -> Result<Arc<GreenNode>, String>;

/// A pack's event-stream entry point: `(events, token side table,
/// error count)` — the shape every pack's `reference::parse_events`
/// exposes for tools that walk raw events instead of trees.
pub type ParseEventsFn = fn(&str) -> (Vec<Event>, Vec<(u16, Range<u32>)>, usize);

/// A pack's diagnostic-name resolver: a side-table diagnostic index to
/// the pack's human-readable message (`"syntax error"`, …).
pub type ErrorMessageFn = fn(u32) -> &'static str;

/// One lex-mode timeline row in the packs' structural shape (the
/// `kind_names` posture — plain tuples, the pack never depends on the
/// registry): `(byte range, mode id, stack depth)`. Mode ids index the
/// facet's [`LexModeFacet::names`] table; the base mode alone is depth
/// 1.
pub type LexModeSpanRow = (Range<u32>, u16, usize);

/// A pack's lex-mode timeline entry point (the §9.3 "lexer mode stack"
/// pane's data): the pack runs its own `lexgen::ModeLexer` over the
/// source and returns the maximal `(range, mode, depth)` runs in scan
/// order — the rows partition `[0, len)`.
pub type LexModeSpansFn = fn(&str) -> Vec<LexModeSpanRow>;

/// A pack's declared lexer modes: the mode names in id order (the
/// pane's stack labels) plus the timeline entry point that runs them.
/// Opt-in — packs without a mode model carry `None`, and consumers
/// refuse by name instead of rendering an empty stack.
#[derive(Clone, Copy, Debug)]
pub struct LexModeFacet {
    /// The declared mode names, in mode-id order.
    pub names: &'static [&'static str],
    /// The timeline entry point (see [`LexModeSpansFn`]).
    pub spans: LexModeSpansFn,
}

/// One parse-state trace row in the facet's structural shape (the
/// `kind_names` posture — plain tuples): `(byte range, shadow state
/// id, token id)`. The token is the lookahead the machine consulted at
/// that decision (the pseudo-EOF decisions carry the empty range at
/// source end and the stranger id [`u16::MAX`]).
pub type TraceRow = (Range<u32>, u32, u16);

/// A machine rejection in the facet's structural shape: `(byte
/// offset, state, expected Looks)` — the offending feed token's offset
/// (source end when the pseudo-EOF carried no action), the state the
/// machine sat in, and the §7.4 expected set as raw `Look` values
/// (`u32::MAX` is the pseudo-EOF), in the automaton's sorted order.
pub type TraceRejection = (u32, u32, Vec<u32>);

/// A pack's parse-state trace entry point (the §9.3 "parse-state trace
/// overlay" pane's data): `(accepted, rows, rejection)` — the pack's
/// registered shadow automaton driven over the source's token feed.
pub type ParseStateTraceFn = fn(&str) -> (bool, Vec<TraceRow>, Option<TraceRejection>);

/// A pack's shadow-automaton facet: the trace fixture's token names in
/// id order (the wire's name resolution for rows and expected sets)
/// plus the trace entry point. Opt-in — a pack without a registered
/// automaton carries `None`, and consumers refuse by name instead of
/// tracing an automaton they do not have.
#[derive(Clone, Copy, Debug)]
pub struct AutomatonFacet {
    /// The token names in the trace's token-id order.
    pub token_names: &'static [&'static str],
    /// The trace entry point (see [`ParseStateTraceFn`]).
    pub trace: ParseStateTraceFn,
}

/// A registered pack: identity, editor aliases, and the entry points.
#[derive(Clone, Copy, Debug)]
pub struct PackEntry {
    /// Pack name (the registry's lookup key).
    pub name: &'static str,
    /// The LSP `languageId` the editor sends for this pack.
    pub language_id: &'static str,
    /// File extensions (without the dot) that map to this pack.
    pub extensions: &'static [&'static str],
    /// The lossless reference parser.
    pub parse: ParseFn,
    /// The event-stream parse (see [`ParseEventsFn`]).
    pub parse_events: ParseEventsFn,
    /// The side-table diagnostic namer (see [`ErrorMessageFn`]).
    pub error_message: ErrorMessageFn,
    /// The implicit root kind the pack's tree builder wraps its event
    /// stream with (each pack's `ROOT_KIND`) — the kind the conformance
    /// gates' balance check wraps raw streams with.
    pub root_kind: u16,
    /// The pack's node-kind names in query spelling, in id order (each
    /// pack's `kinds::KIND_NAMES`) — the canonical name↔id table for
    /// compiling query text against the pack's own kind space (§7.8's
    /// build-time kind validation, §9.3's query matcher). Token kinds
    /// stay unresolvable by name: the documented query subset matches
    /// nodes, and the `_` wildcard covers token children.
    pub kind_names: &'static [(&'static str, u16)],
    /// The pack's declared lexer modes (§7.3's mode stack, §9.3's
    /// "lexer mode stack" pane) — `None` for packs without a mode
    /// model. Attach with [`PackEntry::with_lex_modes`].
    pub lex_modes: Option<LexModeFacet>,
    /// The pack's shadow-automaton facet (§7.4's parse states, §9.3's
    /// "parse-state trace overlay" pane) — `None` for packs without a
    /// registered automaton. Attach with [`PackEntry::with_automaton`].
    pub automaton: Option<AutomatonFacet>,
}

impl PackEntry {
    /// Build an entry from a pack's
    /// [`Language`] impl (roadmap §8's
    /// trait sketch wired into the registry): the entry's name is
    /// [`Language::NAME`] (no duplicate literal), the parse is the trait
    /// behind the structural fn shape
    /// ([`runtime_core::language::parse_fn`] — no dispatch layer), and
    /// the §9.5 compile-time ABI pin rides the pack crate's own
    /// `const _: () = <Pack as Pinned>::PIN;` item. Everything the trait
    /// does not carry (LSP identity, event stream, diagnostics, root
    /// kind, kind names) stays an explicit argument — the registry is
    /// data, not behavior.
    #[must_use]
    pub fn for_language<L: Language<Green = Arc<GreenNode>>>(
        language_id: &'static str,
        extensions: &'static [&'static str],
        parse_events: ParseEventsFn,
        error_message: ErrorMessageFn,
        root_kind: u16,
        kind_names: &'static [(&'static str, u16)],
    ) -> Self {
        Self {
            name: L::NAME,
            language_id,
            extensions,
            parse: parse_fn::<L>(),
            parse_events,
            error_message,
            root_kind,
            kind_names,
            // Facets beyond the trait's shape are opt-in builders —
            // packs attach them where the data exists.
            lex_modes: None,
            automaton: None,
        }
    }

    /// Attach the pack's shadow-automaton facet (§7.4's parse states,
    /// §9.3's "parse-state trace overlay" pane): the trace token names
    /// plus the entry point that drives the pack's registered shadow
    /// automaton over a source. Builder-style, like
    /// [`PackEntry::with_lex_modes`].
    #[must_use]
    pub fn with_automaton(mut self, facet: AutomatonFacet) -> Self {
        self.automaton = Some(facet);
        self
    }

    /// Attach the pack's lex-mode facet (§7.3's mode stack, §9.3's
    /// "lexer mode stack" pane): the mode names plus the timeline entry
    /// point the pack runs over its own `lexgen::ModeLexer` (issue
    /// 022's engine — the facet is a view, the reference parse stays
    /// the conformance surface). Builder-style so the ten registrations
    /// stay one line each and packs without a mode model skip it.
    #[must_use]
    pub fn with_lex_modes(mut self, facet: LexModeFacet) -> Self {
        self.lex_modes = Some(facet);
        self
    }
}

/// The pack registry (fixed registration order — deterministic).
#[derive(Debug, Default, Clone)]
pub struct PackRegistry {
    packs: Vec<PackEntry>,
}

impl PackRegistry {
    /// An empty registry.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Register a pack. Duplicate names shadow nothing — lookup takes
    /// the first registration — so callers keep one entry per pack.
    pub fn register(&mut self, entry: PackEntry) {
        self.packs.push(entry);
    }

    /// The reference registry: every shipped pack, language order
    /// (flagships first, then the community packs).
    #[must_use]
    pub fn reference() -> Self {
        let mut registry = Self::new();
        registry.register(
            PackEntry::for_language::<packs_json::Json>(
                "json",
                &["json"][..],
                packs_json::reference::parse_events,
                packs_json::reference::error_message,
                packs_json::reference::ROOT_KIND,
                packs_json::kinds::KIND_NAMES,
            )
            // The §7.4 automaton facet: the harness trace fixture's
            // shadow automaton driven positionally — §9.3's
            // "parse-state trace overlay" pane's data.
            .with_automaton(AutomatonFacet {
                token_names: harness::trace::TOKEN_NAMES,
                trace: harness::trace::trace,
            }),
        );
        registry.register(PackEntry::for_language::<packs_toml::Toml>(
            "toml",
            &["toml"][..],
            packs_toml::reference::parse_events,
            packs_toml::reference::error_message,
            packs_toml::ROOT_KIND,
            packs_toml::kinds::KIND_NAMES,
        ));
        registry.register(PackEntry::for_language::<packs_python::Python>(
            "python",
            &["py"][..],
            packs_python::reference::parse_events,
            packs_python::reference::error_message,
            packs_python::ROOT_KIND,
            packs_python::kinds::KIND_NAMES,
        ));
        registry.register(PackEntry::for_language::<packs_typescript::TypeScript>(
            "typescript",
            &["ts", "tsx", "mts", "cts"][..],
            packs_typescript::reference::parse_events,
            packs_typescript::reference::error_message,
            packs_typescript::ROOT_KIND,
            packs_typescript::kinds::KIND_NAMES,
        ));
        registry.register(PackEntry::for_language::<packs_rust::Rust>(
            "rust",
            &["rs"][..],
            packs_rust::reference::parse_events,
            packs_rust::reference::error_message,
            packs_rust::ROOT_KIND,
            packs_rust::kinds::KIND_NAMES,
        ));
        registry.register(PackEntry::for_language::<packs_c::C>(
            "c",
            &["c", "h"][..],
            packs_c::reference::parse_events,
            packs_c::reference::error_message,
            packs_c::ROOT_KIND,
            packs_c::kinds::KIND_NAMES,
        ));
        registry.register(PackEntry::for_language::<packs_sql::Sql>(
            "sql",
            &["sql"][..],
            packs_sql::reference::parse_events,
            packs_sql::reference::error_message,
            packs_sql::ROOT_KIND,
            packs_sql::kinds::KIND_NAMES,
        ));
        registry.register(PackEntry::for_language::<packs_ini::Ini>(
            "ini",
            &["ini"][..],
            packs_ini::reference::parse_events,
            packs_ini::reference::error_message,
            packs_ini::ROOT_KIND,
            packs_ini::kinds::KIND_NAMES,
        ));
        registry.register(
            PackEntry::for_language::<packs_csv::Csv>(
                "csv",
                &["csv"][..],
                packs_csv::reference::parse_events,
                packs_csv::reference::error_message,
                packs_csv::ROOT_KIND,
                packs_csv::kinds::KIND_NAMES,
            )
            // The §7.3 mode-stack facet: the pack's declared csv/quoted
            // modes ride the lexgen mode lexer (issue 022) — §9.3's
            // "lexer mode stack" pane's data.
            .with_lex_modes(LexModeFacet {
                names: packs_csv::modes::MODE_NAMES,
                spans: packs_csv::modes::mode_spans,
            }),
        );
        registry.register(PackEntry::for_language::<packs_markdown::Markdown>(
            "markdown",
            &["md", "markdown"][..],
            packs_markdown::reference::parse_events,
            packs_markdown::reference::error_message,
            packs_markdown::ROOT_KIND,
            packs_markdown::kinds::KIND_NAMES,
        ));
        registry
    }

    /// Look up a pack by name.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&PackEntry> {
        self.packs.iter().find(|entry| entry.name == name)
    }

    /// Look up a pack by LSP `languageId` (case-insensitive).
    #[must_use]
    pub fn for_language(&self, language_id: &str) -> Option<&PackEntry> {
        self.packs
            .iter()
            .find(|entry| entry.language_id.eq_ignore_ascii_case(language_id))
    }

    /// Look up a pack by file extension (case-insensitive, leading dot
    /// tolerated).
    #[must_use]
    pub fn for_extension(&self, extension: &str) -> Option<&PackEntry> {
        let extension = extension.trim_start_matches('.');
        self.packs.iter().find(|entry| {
            entry
                .extensions
                .iter()
                .any(|known| known.eq_ignore_ascii_case(extension))
        })
    }

    /// Resolve the pack for a document uri: the uri path's final
    /// extension (plain split — no percent-decoding). `None` when the
    /// uri has no extension (`file:///x/.gitignore` is a dotfile, not
    /// an extension).
    #[must_use]
    pub fn for_uri(&self, uri: &str) -> Option<&PackEntry> {
        let path = uri.split(['?', '#']).next().unwrap_or(uri);
        let file = path.rsplit(['/', '\\']).next().unwrap_or(path);
        let (_, extension) = file.split_once('.')?;
        if extension.is_empty() {
            return None;
        }
        self.for_extension(extension)
    }

    /// The registered entries in registration order.
    #[must_use]
    pub fn entries(&self) -> &[PackEntry] {
        &self.packs
    }

    /// Registered pack names in registration order.
    #[must_use]
    pub fn names(&self) -> Vec<&'static str> {
        self.packs.iter().map(|entry| entry.name).collect()
    }

    /// Number of registered packs.
    #[must_use]
    pub fn len(&self) -> usize {
        self.packs.len()
    }

    /// Whether the registry is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.packs.is_empty()
    }

    /// The §16.C.2 per-region grammar switch ("markdown+code fences"):
    /// parse `source` as `host` and hand every fenced code region to the
    /// pack its info string names (lookup by `languageId`, then file
    /// extension). Regions whose info resolves to no registered pack —
    /// and bare fences — stay host text: no entry, the host tree keeps
    /// their bytes losslessly. Regions return in document order (the
    /// detector's order), each carrying the region pack's OWN root — the
    /// seam never merges kind spaces across packs.
    ///
    /// Only the markdown pack declares a region model today (`packs_
    /// markdown::code_fences`); hosts without one have no regions — the
    /// switch is a no-op. The context-hash half of §16.C.2's default
    /// (region reuse keyed on the switch) hooks into the incremental
    /// engine's `ContextHash` seam; the switch itself is this seam.
    ///
    /// # Errors
    /// Unknown `host` pack (the named refusal, mirroring the CLI's
    /// discipline), or a structural parse error from the host or a
    /// region pack (both are internal contracts — content errors
    /// recover losslessly instead).
    pub fn parse_code_regions(&self, host: &str, source: &str) -> Result<Vec<CodeRegion>, String> {
        let Some(entry) = self.get(host) else {
            return Err(format!(
                "unknown pack: {host} (registered: {:?})",
                self.names()
            ));
        };
        if entry.name != "markdown" {
            return Ok(Vec::new());
        }
        let mut regions = Vec::new();
        for fence in packs_markdown::code_fences(source) {
            if fence.info.is_empty() {
                continue;
            }
            let Some(region_pack) = self
                .for_language(&fence.info)
                .or_else(|| self.for_extension(&fence.info))
            else {
                continue; // unregistered language: the fence stays host text
            };
            let start = usize::try_from(fence.body.start)
                .unwrap_or(0)
                .min(source.len());
            let end = usize::try_from(fence.body.end)
                .unwrap_or(0)
                .min(source.len())
                .max(start);
            let body = &source[start..end];
            let tree = (region_pack.parse)(body)?;
            regions.push(CodeRegion {
                language: region_pack.name,
                info: fence.info,
                body: fence.body,
                whole: fence.whole,
                tree,
            });
        }
        Ok(regions)
    }
}

/// One switched region (§16.C.2): the fence's language (the registered
/// pack the region switched to), its info string, the body/whole byte
/// ranges in the host document, and the region pack's own lossless
/// parse of the body.
#[derive(Debug, Clone)]
pub struct CodeRegion {
    /// The pack the region switched to (the registry's lookup hit).
    pub language: &'static str,
    /// The fence's info string (trimmed; the switch key).
    pub info: String,
    /// The region body's byte range in the host document.
    pub body: Range<u32>,
    /// The whole fence's byte range (both fence lines included).
    pub whole: Range<u32>,
    /// The region pack's lossless parse of the body — its own root and
    /// its own kind space.
    pub tree: Arc<GreenNode>,
}

#[cfg(test)]
mod tests;
