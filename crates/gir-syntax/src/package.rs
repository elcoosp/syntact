//! The §5.2 package layout: a multi-file `.gir` package directory
//! (roadmap §5.2, *"Package layout (v2)"*).
//!
//! Plan line pinned (§5.2): *"mylang.gir/ … manifest.kdl — metadata,
//! capabilities, opt-level, dialects; grammar.kdl — syntax rules;
//! tokens.kdl — tokens, literals, keywords, trivia policy; scanner.kdl
//! — lexical modes, indentation, templates, externals; recovery.kdl —
//! sync sets, repair costs, missing-token policy; incremental.kdl —
//! reuse boundaries, context keys, margins; indexing.kdl —
//! structural-index scope (opt-in, ADR-011)"*.
//!
//! Before this module the loader accepted one KDL document per load
//! ([`crate::load`]); the §5.2 anatomy had no loader — a package
//! directory could only be hand-merged into one file first. This
//! module is the package seam: each file contributes its top-level
//! nodes to one merged surface document loaded by the exact
//! single-document walk ([`crate::load`]), so a package and its
//! equivalent single file lower to the same IR by construction. The
//! package layer adds what a single file cannot carry:
//!
//! - **`manifest.kdl`** — the package identity (§5.2's *"metadata,
//!   capabilities, opt-level, dialects"*): `name` must agree with the
//!   `language` node's, `version` fills an absent language version,
//!   `dialects` extend the language node's declared set (§5.4 row 6's
//!   mapping — manifest order first), `capabilities` and `opt-level`
//!   are recorded for consumers ([`OptLevel::O1`] is §9.1's *"O1
//!   default"*).
//! - **Per-file section discipline** — §5.2's file comments assign
//!   each section a home; a known section in the wrong file is a
//!   recorded [`PackageWarning::MisplacedSection`] (the load still
//!   succeeds — the forward-compat posture of §5.1 principle 5).
//! - **Provenance** — one [`LayoutFile`] row per loaded file, in the
//!   roadmap's listing order, naming the sections it contributed.
//!
//! `manifest.kdl` + `grammar.kdl` are required; the other §5.2 KDL
//! files are optional-if-present (mirroring the single-document
//! format, where those sections are optional). The `queries/`
//! directory is package data too — [`PackageDoc::queries`] discovers
//! it for §7.8's build-time validation.

use std::fs;
use std::path::Path;

use gir_ir::Grammar;
use kdl::{KdlDocument, KdlEntry, KdlNode};

use crate::error::{ByteSpan, SurfaceError};
use crate::loader::{as_string, load, positional, span_of};

/// The §5.2 files the package loader reads, in the roadmap's listing
/// order (the merge order and the layout rows' order).
const ROLES: [FileRole; 7] = [
    FileRole::Manifest,
    FileRole::Grammar,
    FileRole::Tokens,
    FileRole::Scanner,
    FileRole::Recovery,
    FileRole::Incremental,
    FileRole::Indexing,
];

/// The top-level section names the surface knows (the loader's
/// consumed sections plus the package layer's `manifest`): a known
/// name outside its §5.2 file is a misplacement, an unknown name is
/// the merged document's forward-compat warning (§5.1 principle 5).
const KNOWN_SECTIONS: [&str; 8] = [
    "manifest",
    "language",
    "grammar",
    "tokens",
    "scanner",
    "recovery",
    "incremental",
    "indexing",
];

/// One §5.2 package file's role.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileRole {
    /// `manifest.kdl` — metadata, capabilities, opt-level, dialects.
    Manifest,
    /// `grammar.kdl` — syntax rules (and, canonically, the `language`
    /// metadata node).
    Grammar,
    /// `tokens.kdl` — tokens, literals, keywords, trivia policy.
    Tokens,
    /// `scanner.kdl` — lexical modes, indentation, templates,
    /// externals.
    Scanner,
    /// `recovery.kdl` — sync sets, repair costs, missing-token policy.
    Recovery,
    /// `incremental.kdl` — reuse boundaries, context keys, margins.
    Incremental,
    /// `indexing.kdl` — structural-index scope (opt-in, ADR-011).
    Indexing,
}

impl FileRole {
    /// The file's §5.2 name.
    #[must_use]
    pub const fn file_name(self) -> &'static str {
        match self {
            Self::Manifest => "manifest.kdl",
            Self::Grammar => "grammar.kdl",
            Self::Tokens => "tokens.kdl",
            Self::Scanner => "scanner.kdl",
            Self::Recovery => "recovery.kdl",
            Self::Incremental => "incremental.kdl",
            Self::Indexing => "indexing.kdl",
        }
    }

    /// The top-level section the role owns (its own contribution).
    #[must_use]
    pub const fn section_name(self) -> &'static str {
        match self {
            Self::Manifest => "manifest",
            Self::Grammar => "grammar",
            Self::Tokens => "tokens",
            Self::Scanner => "scanner",
            Self::Recovery => "recovery",
            Self::Incremental => "incremental",
            Self::Indexing => "indexing",
        }
    }

    /// The two required roles (`manifest.kdl` + `grammar.kdl`): their
    /// absence refuses the load.
    const fn required(self) -> bool {
        matches!(self, Self::Manifest | Self::Grammar)
    }
}

/// The §7.10 optimization tier a package declares (`opt-level=`,
/// §5.2's manifest comment; §9.1 row 2's *"O1 default"*). Recorded for
/// consumers — the loader does not act on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OptLevel {
    /// `o0` — dev loop, playground (§7.10's tier table).
    O0,
    /// `o1` — the default `syntact build` tier (§9.1 row 2).
    O1,
    /// `o2` — release specialization (§7.10's tier table).
    O2,
    /// `o3` — PGO-maxed flagship tier (§7.10's tier table).
    O3,
}

impl OptLevel {
    /// The tier's canonical word (`"o0"`–`"o3"`, §7.10's names).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::O0 => "o0",
            Self::O1 => "o1",
            Self::O2 => "o2",
            Self::O3 => "o3",
        }
    }
}

/// The parsed `manifest.kdl` (§5.2: *"manifest.kdl — metadata,
/// capabilities, opt-level, dialects"*).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Manifest {
    /// The package's language name — must agree with the `language`
    /// node's name.
    pub name: String,
    /// The package's version string; empty when the manifest does not
    /// declare one.
    pub version: String,
    /// The declared optimization tier (`opt-level=`, §7.10's tiers);
    /// [`OptLevel::O1`] when absent.
    pub opt_level: OptLevel,
    /// The declared capability names (`capabilities=`), in declaration
    /// order. Free-form by design: consumers gate on the names they
    /// know.
    pub capabilities: Vec<String>,
    /// The declared dialect names (`dialects=`, §5.4 row 6) — they
    /// extend the `language` node's set, manifest order first.
    pub dialects: Vec<String>,
    /// The `manifest` node span (within `manifest.kdl`).
    pub span: ByteSpan,
}

/// One loaded package file's provenance row (§5.2's anatomy, in the
/// roadmap's listing order).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayoutFile {
    /// The file's role.
    pub role: FileRole,
    /// The file's §5.2 name (e.g. `"manifest.kdl"`).
    pub name: String,
    /// The top-level sections the file contributed, in document order.
    pub sections: Vec<String>,
}

/// A package-structure finding (the merged document's own
/// [`crate::SurfaceWarning`]s ride on [`PackageDoc::doc`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PackageWarning {
    /// A known section in a file §5.2 does not assign it to (the
    /// roadmap's file comments are the assignment). The load
    /// succeeds — the section still merges — but the structure is
    /// recorded for authors and linters.
    MisplacedSection {
        /// The file the section was found in.
        file: String,
        /// The section's name.
        name: String,
    },
}

impl std::fmt::Display for PackageWarning {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::MisplacedSection { file, name } => {
                write!(f, "`{name}` section in {file} — §5.2 assigns it elsewhere")
            }
        }
    }
}

impl std::error::Error for PackageWarning {}

/// A `.gir` package loaded from its §5.2 directory layout.
#[derive(Debug, Clone)]
pub struct PackageDoc {
    /// The parsed `manifest.kdl`.
    pub manifest: Manifest,
    /// The merged surface document — the same shape a single-file
    /// [`crate::load`] produces, so every downstream consumer (IR
    /// lowering, rendering, the CLI's grammar half) works unchanged.
    pub doc: crate::doc::GirDoc,
    /// One provenance row per loaded file, in §5.2's listing order.
    pub layout: Vec<LayoutFile>,
    /// Package-structure findings, in file order.
    pub package_warnings: Vec<PackageWarning>,
    /// The `queries/*.scm-q` files (§5.2's package layout, §7.8's
    /// build-time validation), sorted by file name for determinism.
    pub queries: Vec<PackageQuery>,
    /// The `corpus/` files (§5.2's *"corpus/ — conformance cases
    /// (+ expectations)"*), sorted by file name for determinism. The
    /// raw text rides verbatim: the corpus format is the consumer's
    /// (the harness's `=== name` / `tolerated N` / `---` format,
    /// issue 017), the loader is discovery only.
    pub corpus: Vec<PackageCorpus>,
}

/// One `queries/*.scm-q` file (§5.2's layout): its stem and its query
/// text, ready for [`crate::package::PackageDoc::kind_resolver`] +
/// `query::compile` (§7.8's build-time kind validation).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackageQuery {
    /// The file stem (e.g. `"pairs"` for `queries/pairs.scm-q`).
    pub name: String,
    /// The query text.
    pub text: String,
}

/// One `corpus/` file (§5.2's *"corpus/ — conformance cases
/// (+ expectations)"*): its file name and its verbatim text, ready for
/// `harness::corpus::Corpus::parse` (the consumer's format, issue
/// 017). The name is the full file name (the corpus format has no
/// canonical extension, so unlike [`PackageQuery`] there is no stem
/// to carry).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackageCorpus {
    /// The corpus file's name (e.g. `"pairs.corpus"`).
    pub name: String,
    /// The corpus text, verbatim.
    pub text: String,
}

impl PackageDoc {
    /// Lower the merged document to the canonical IR — the same
    /// [`crate::doc::GirDoc::to_grammar`] the single-file path exposes.
    ///
    /// # Errors
    /// Anything [`crate::load`] reports over the merged document.
    pub fn to_grammar(&self) -> Result<Grammar, SurfaceError> {
        self.doc.to_grammar()
    }

    /// The package's node-kind name space in query spelling (§7.8's
    /// build-time kind validation): the tree-visible rules first (in
    /// surface order), then the tree-visible tokens (in surface
    /// order), ids strictly ascending — the same convention the
    /// shipped packs' `kinds::KIND_NAMES` tables follow. Token kinds
    /// stay unresolvable by name (the documented query subset matches
    /// nodes; the `_` wildcard covers token children).
    #[must_use]
    pub fn kind_names(&self) -> Vec<(String, u16)> {
        let mut names = Vec::new();
        for rule in &self.doc.rules {
            if rule.node {
                names.push((
                    rule.name.clone(),
                    u16::try_from(names.len()).unwrap_or(u16::MAX),
                ));
            }
        }
        for token in &self.doc.tokens {
            if token.node {
                names.push((
                    token.name.clone(),
                    u16::try_from(names.len()).unwrap_or(u16::MAX),
                ));
            }
        }
        names
    }

    /// The name space as a [`query::KindResolver`] — compile package
    /// queries against the package's own kinds (§7.8: *"every pattern
    /// in `queries/*.scm-q` is validated against the grammar (unknown
    /// node kinds/fields are build errors)"*).
    #[must_use]
    pub fn kind_resolver(&self) -> PackageKinds {
        PackageKinds {
            names: self.kind_names(),
        }
    }
}

/// The package's kind name space as a `query::KindResolver`
/// (§7.8's build-time validation seam).
#[derive(Debug, Clone)]
pub struct PackageKinds {
    names: Vec<(String, u16)>,
}

impl query::KindResolver for PackageKinds {
    fn resolve(&self, name: &str) -> Option<u16> {
        self.names
            .iter()
            .find(|(candidate, _)| candidate == name)
            .map(|(_, id)| *id)
    }
}

/// Everything [`load_package`] refuses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PackageError {
    /// The path is not a directory.
    NotADirectory {
        /// The offending path.
        path: String,
    },
    /// A package file could not be read.
    Read {
        /// The file's path.
        path: String,
        /// The reader's message.
        message: String,
    },
    /// A required §5.2 file is absent (`manifest.kdl`/`grammar.kdl`).
    MissingFile {
        /// The missing file's role.
        role: FileRole,
    },
    /// `manifest.kdl` exists but declares no `manifest` node.
    MissingManifest {
        /// The file's name (always `manifest.kdl` today).
        file: String,
    },
    /// A file's KDL text does not parse.
    Kdl {
        /// The file's name.
        file: String,
        /// Where the parse failed (within that file's text).
        span: ByteSpan,
        /// The parser's message.
        message: String,
    },
    /// `manifest.kdl` declares a second `manifest` node.
    DuplicateManifest {
        /// The file's name.
        file: String,
        /// The second node's span.
        span: ByteSpan,
    },
    /// The `manifest` node lacks its name argument.
    ManifestMissingName {
        /// The file's name.
        file: String,
        /// The node span.
        span: ByteSpan,
    },
    /// A `manifest` property key the package layer never reads (§5.1
    /// principle 5's *"unknown annotations are errors"* gate, mirrored
    /// from the loader's annotation discipline).
    UnknownAnnotation {
        /// The file's name.
        file: String,
        /// The unknown key.
        name: String,
        /// The entry span.
        span: ByteSpan,
    },
    /// A `manifest` property has the wrong value shape (a bad tier
    /// name, an empty list entry, a non-string).
    BadValue {
        /// The file's name.
        file: String,
        /// What was expected.
        expected: String,
        /// The entry span.
        span: ByteSpan,
    },
    /// The manifest and the `language` node disagree on the package's
    /// identity (`name`/`version`).
    IdentityMismatch {
        /// The disagreeing field.
        field: String,
        /// The manifest's value.
        manifest_value: String,
        /// The `language` node's value.
        language_value: String,
    },
    /// The merged document failed the single-document load (a surface
    /// or IR refusal, span relative to the merged text).
    Surface(SurfaceError),
}

impl std::fmt::Display for PackageError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotADirectory { path } => {
                write!(f, "{path}: not a directory (a package is a §5.2 directory)")
            }
            Self::Read { path, message } => write!(f, "{path}: {message}"),
            Self::MissingFile { role } => {
                write!(
                    f,
                    "missing {} — a §5.2 package requires it",
                    role.file_name()
                )
            }
            Self::MissingManifest { file } => {
                write!(f, "{file}: no `manifest` node at the top level")
            }
            Self::Kdl {
                file,
                span,
                message,
            } => {
                write!(
                    f,
                    "{file}: KDL parse error at byte {}: {message}",
                    span.start
                )
            }
            Self::DuplicateManifest { file, span } => {
                write!(
                    f,
                    "{file}: `manifest` declared twice at byte {}",
                    span.start
                )
            }
            Self::ManifestMissingName { file, span } => {
                write!(
                    f,
                    "{file}: `manifest` needs a name argument at byte {}",
                    span.start
                )
            }
            Self::UnknownAnnotation { file, name, span } => {
                write!(
                    f,
                    "{file}: unknown annotation `{name}` at byte {}",
                    span.start
                )
            }
            Self::BadValue {
                file,
                expected,
                span,
            } => {
                write!(f, "{file}: expected {expected} at byte {}", span.start)
            }
            Self::IdentityMismatch {
                field,
                manifest_value,
                language_value,
            } => write!(
                f,
                "manifest {field} `{manifest_value}` disagrees with the language node's \
                 `{language_value}`"
            ),
            Self::Surface(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for PackageError {}

/// Load a §5.2 package directory: `manifest.kdl` + `grammar.kdl`
/// (required) plus the optional `tokens.kdl`/`scanner.kdl`/
/// `recovery.kdl`/`incremental.kdl`/`indexing.kdl`, each contributing
/// its top-level nodes to one merged surface document. The manifest's
/// identity is enforced against the `language` node; its dialects
/// extend the language node's set; every loaded file's contribution
/// is recorded in [`PackageDoc::layout`].
///
/// # Errors
/// [`PackageError`] for the package-structure refusals plus anything
/// [`crate::load`] reports over the merged document.
pub fn load_package(dir: &Path) -> Result<PackageDoc, PackageError> {
    if !dir.is_dir() {
        return Err(PackageError::NotADirectory {
            path: dir.display().to_string(),
        });
    }
    let mut manifest: Option<Manifest> = None;
    let mut merged: Vec<String> = Vec::new();
    let mut layout: Vec<LayoutFile> = Vec::new();
    let mut package_warnings: Vec<PackageWarning> = Vec::new();
    for role in ROLES {
        let path = dir.join(role.file_name());
        if !path.exists() {
            if role.required() {
                return Err(PackageError::MissingFile { role });
            }
            continue;
        }
        let text = fs::read_to_string(&path).map_err(|error| PackageError::Read {
            path: path.display().to_string(),
            message: error.to_string(),
        })?;
        let document = KdlDocument::parse(&text).map_err(|error| {
            let diagnostic = error.diagnostics.first();
            PackageError::Kdl {
                file: role.file_name().to_owned(),
                span: diagnostic.map_or_else(|| ByteSpan::empty(0), |d| ByteSpan::from(d.span)),
                message: diagnostic
                    .and_then(|d| d.message.clone())
                    .unwrap_or_else(|| "parse error".to_owned()),
            }
        })?;
        let mut retained: Vec<&str> = Vec::new();
        let mut sections: Vec<String> = Vec::new();
        for node in document.nodes() {
            let name = node.name().value();
            if role == FileRole::Manifest && name == "manifest" {
                if manifest.is_some() {
                    return Err(PackageError::DuplicateManifest {
                        file: role.file_name().to_owned(),
                        span: span_of(node),
                    });
                }
                manifest = Some(parse_manifest(node, role.file_name())?);
                sections.push(name.to_owned());
                continue; // consumed by the package layer, not the grammar surface
            }
            if name == role.section_name()
                || (name == "language" && matches!(role, FileRole::Manifest | FileRole::Grammar))
            {
                sections.push(name.to_owned());
            } else if KNOWN_SECTIONS.contains(&name) {
                package_warnings.push(PackageWarning::MisplacedSection {
                    file: role.file_name().to_owned(),
                    name: name.to_owned(),
                });
                sections.push(name.to_owned());
            }
            let span = span_of(node);
            retained.push(&text[span.start..span.end]);
        }
        if role == FileRole::Manifest && manifest.is_none() {
            return Err(PackageError::MissingManifest {
                file: role.file_name().to_owned(),
            });
        }
        merged.push(retained.join("\n"));
        layout.push(LayoutFile {
            role,
            name: role.file_name().to_owned(),
            sections,
        });
    }
    let merged_text = merged.join("\n");
    let mut doc = load(&merged_text).map_err(PackageError::Surface)?;
    let manifest = manifest.expect("manifest.kdl required and parsed above");
    // The manifest is the package identity (§5.2's "metadata"): the
    // name must agree; an absent language version adopts the
    // manifest's; the manifest's dialects extend the language node's
    // (§5.4 row 6), manifest order first, duplicates collapse.
    if manifest.name != doc.language.name {
        return Err(PackageError::IdentityMismatch {
            field: "name".to_owned(),
            manifest_value: manifest.name.clone(),
            language_value: doc.language.name.clone(),
        });
    }
    if !manifest.version.is_empty() {
        if doc.language.version.is_empty() {
            doc.language.version.clone_from(&manifest.version);
        } else if doc.language.version != manifest.version {
            return Err(PackageError::IdentityMismatch {
                field: "version".to_owned(),
                manifest_value: manifest.version.clone(),
                language_value: doc.language.version.clone(),
            });
        }
    }
    let mut dialects: Vec<String> = Vec::new();
    for dialect in manifest.dialects.iter().chain(doc.language.dialects.iter()) {
        if !dialects.contains(dialect) {
            dialects.push(dialect.clone());
        }
    }
    doc.language.dialects = dialects;
    let queries = discover_queries(dir)?;
    let corpus = discover_corpus(dir)?;
    Ok(PackageDoc {
        manifest,
        doc,
        layout,
        package_warnings,
        queries,
        corpus,
    })
}

/// Load a §5.2 package directory and lower the merged document to the
/// canonical IR — the package counterpart of
/// [`crate::load_grammar`].
///
/// # Errors
/// Anything [`load_package`] reports.
pub fn load_package_grammar(dir: &Path) -> Result<Grammar, PackageError> {
    load_package(dir)?
        .to_grammar()
        .map_err(PackageError::Surface)
}

/// Discover the package's `queries/*.scm-q` files (§5.2's layout):
/// sorted by file name for determinism; a missing `queries/`
/// directory is an empty list.
///
/// # Errors
/// [`PackageError::Read`] when a query file exists but cannot be read.
fn discover_queries(dir: &Path) -> Result<Vec<PackageQuery>, PackageError> {
    let Ok(entries) = fs::read_dir(dir.join("queries")) else {
        return Ok(Vec::new());
    };
    let mut files: Vec<std::path::PathBuf> = entries
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("scm-q"))
        })
        .collect();
    files.sort();
    files
        .into_iter()
        .map(|path| {
            let name = path
                .file_stem()
                .map_or_else(String::new, |stem| stem.to_string_lossy().into_owned());
            let text = fs::read_to_string(&path).map_err(|error| PackageError::Read {
                path: path.display().to_string(),
                message: error.to_string(),
            })?;
            Ok(PackageQuery { name, text })
        })
        .collect()
}

/// Discover the package's `corpus/` files (§5.2's *"corpus/ —
/// conformance cases (+ expectations)"*): every regular file in the
/// directory, sorted by file name for determinism; a missing
/// `corpus/` directory is an empty list. The raw text rides verbatim
/// — the corpus format is the consumer's (the harness's, issue 017),
/// the loader is discovery only.
///
/// # Errors
/// [`PackageError::Read`] when a corpus file exists but cannot be read.
fn discover_corpus(dir: &Path) -> Result<Vec<PackageCorpus>, PackageError> {
    let Ok(entries) = fs::read_dir(dir.join("corpus")) else {
        return Ok(Vec::new());
    };
    let mut files: Vec<std::path::PathBuf> = entries
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| path.is_file())
        .collect();
    files.sort();
    files
        .into_iter()
        .map(|path| {
            let name = path
                .file_name()
                .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
            let text = fs::read_to_string(&path).map_err(|error| PackageError::Read {
                path: path.display().to_string(),
                message: error.to_string(),
            })?;
            Ok(PackageCorpus { name, text })
        })
        .collect()
}

/// Parse the `manifest` node (§5.2: *"metadata, capabilities,
/// opt-level, dialects"*): a positional name string plus the
/// `version`/`opt-level`/`capabilities`/`dialects` properties —
/// anything else is the §5.1 principle 5 unknown-annotation refusal.
///
/// # Errors
/// [`PackageError::ManifestMissingName`], [`PackageError::UnknownAnnotation`],
/// [`PackageError::BadValue`].
fn parse_manifest(node: &KdlNode, file: &str) -> Result<Manifest, PackageError> {
    let span = span_of(node);
    let name = match positional(node).next() {
        Some(entry) => as_string(entry)
            .map_err(|_| manifest_bad_value(file, "a language name string", entry.span()))?
            .to_owned(),
        None => {
            return Err(PackageError::ManifestMissingName {
                file: file.to_owned(),
                span,
            });
        }
    };
    let mut manifest = Manifest {
        name,
        version: String::new(),
        opt_level: OptLevel::O1,
        capabilities: Vec::new(),
        dialects: Vec::new(),
        span,
    };
    for entry in node.entries().iter().filter(|entry| entry.name().is_some()) {
        let key = entry
            .name()
            .map_or_else(String::new, |name| name.value().to_owned());
        match key.as_str() {
            "version" => {
                as_string(entry)
                    .map_err(|_| manifest_bad_value(file, "a version string", entry.span()))?
                    .clone_into(&mut manifest.version);
            }
            "opt-level" => {
                let word = as_string(entry)
                    .map_err(|_| manifest_bad_value(file, "a tier name", entry.span()))?;
                manifest.opt_level = match word.to_ascii_lowercase().as_str() {
                    "o0" => OptLevel::O0,
                    "o1" => OptLevel::O1,
                    "o2" => OptLevel::O2,
                    "o3" => OptLevel::O3,
                    _ => {
                        return Err(manifest_bad_value(
                            file,
                            "one of \"o0\", \"o1\", \"o2\", \"o3\" (opt-level)",
                            entry.span(),
                        ));
                    }
                };
            }
            "capabilities" => {
                manifest.capabilities = string_list(entry, file, "capabilities")?;
            }
            "dialects" => {
                manifest.dialects = string_list(entry, file, "dialect")?;
            }
            _ => {
                return Err(PackageError::UnknownAnnotation {
                    file: file.to_owned(),
                    name: key,
                    span: ByteSpan::from(entry.span()),
                });
            }
        }
    }
    Ok(manifest)
}

/// The [`PackageError::BadValue`] constructor for manifest properties.
fn manifest_bad_value(file: &str, expected: &str, span: miette::SourceSpan) -> PackageError {
    PackageError::BadValue {
        file: file.to_owned(),
        expected: expected.to_owned(),
        span: ByteSpan::from(span),
    }
}

/// A comma-separated name list (the loader's `dialects` discipline): a
/// string property, no empty names.
///
/// # Errors
/// [`PackageError::BadValue`] for a non-string or an empty name.
fn string_list(entry: &KdlEntry, file: &str, what: &str) -> Result<Vec<String>, PackageError> {
    let text = as_string(entry).map_err(|_| {
        manifest_bad_value(
            file,
            &format!("a comma-separated {what} list"),
            entry.span(),
        )
    })?;
    let mut names = Vec::new();
    for name in text.split(',') {
        let name = name.trim();
        if name.is_empty() {
            return Err(manifest_bad_value(
                file,
                &format!("a comma-separated {what} list (no empty names)"),
                entry.span(),
            ));
        }
        names.push(name.to_owned());
    }
    Ok(names)
}
