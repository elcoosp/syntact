//! KDL loading: `.gir` text → span-preserving [`GirDoc`] (issue 004).
//!
//! The surface grammar (valid KDL throughout):
//!
//! ```kdl
//! language "json" version="1.0.0" extension="json" unicode="true"
//!
//! tokens {
//!     number kind=re "[0-9]+" node="true"
//!     lbrace kind=lit "{"
//! }
//!
//! grammar {
//!     value     kind=alt object array string number
//!     object    kind=seq "{" pair-list opt "}" node="true" reuse="true"
//!     pair-list kind=sep element=pair separator="," allow-trailing="true"
//!     pair      kind=seq string ":" value
//! }
//! ```
//!
//! `(seq)` markers (`opt`, `rep`, `rep1`, `and`, `not`) are bare
//! identifiers that bind **backward** to the preceding element. Quoted
//! strings inside a `(seq)` body are anonymous literal tokens.

use kdl::{KdlDocument, KdlEntry, KdlNode, KdlValue};

use crate::doc::{
    GirDoc, ItemSurf, LanguageMeta, Marker, RuleDecl, RuleKindSurf, SepCfg, SeqEl, TokenDecl,
    TokenKindSurf,
};
use crate::error::{ByteSpan, SurfaceError, SurfaceWarning};

/// Reserved words usable as backward-binding markers in `(seq)` bodies.
pub const RESERVED_MARKERS: [&str; 5] = ["opt", "rep", "rep1", "and", "not"];

// The annotation keys each node type reads (roadmap §5.1 principle 5's
// *"unknown annotations are errors"* gate: a named entry outside its
// node's set refuses at the entry's span — a misspelled key never
// vanishes between the surface and the IR). Keys a rule kind does not
// apply (`element=` on a `(seq)` rule) stay the §5.1 principle 3
// inference-vs-hint concern, not unknown annotations.
const LANGUAGE_KEYS: [&str; 6] = [
    "version",
    "extension",
    "unicode",
    "dialects",
    "ir-min",
    "ir-max",
];
const TOKEN_KEYS: [&str; 4] = ["kind", "node", "trivia", "index-bound"];
const RULE_KEYS: [&str; 17] = [
    "kind",
    "node",
    "reuse",
    "wrap-error",
    "allow-ambiguous",
    "sync",
    "insert",
    "cold",
    "fragile",
    "margin",
    "dialect",
    "element",
    "separator",
    "allow-trailing",
    "lbp",
    "rbp",
    "assoc",
];

/// Parse `.gir` KDL text into a span-preserving [`GirDoc`].
///
/// Unknown top-level sections are not structural problems: they are
/// recorded on the returned document ([`GirDoc::warnings`], roadmap
/// §5.1 principle 5's forward-compat contract) and skipped.
///
/// # Errors
/// [`SurfaceError`] with the offending [`ByteSpan`] for any structural
/// problem: unknown kinds, duplicate names, malformed entries, reserved
/// words, unknown annotations.
pub fn load(text: &str) -> Result<GirDoc, SurfaceError> {
    let doc = KdlDocument::parse(text).map_err(|err| {
        let diagnostic = err.diagnostics.first();
        let span = diagnostic.map_or_else(|| ByteSpan::empty(0), |d| ByteSpan::from(d.span));
        let message = diagnostic
            .and_then(|d| d.message.clone())
            .unwrap_or_else(|| "parse error".to_owned());
        SurfaceError::Kdl { span, message }
    })?;
    Loader::new(text).load_document(&doc)
}

struct Loader<'t> {
    text: &'t str,
    names: std::collections::HashSet<String>,
}

impl<'t> Loader<'t> {
    fn new(text: &'t str) -> Self {
        Self {
            text,
            names: std::collections::HashSet::new(),
        }
    }

    fn load_document(&mut self, doc: &KdlDocument) -> Result<GirDoc, SurfaceError> {
        let mut language: Option<LanguageMeta> = None;
        let mut tokens: Vec<TokenDecl> = Vec::new();
        let mut rules: Vec<RuleDecl> = Vec::new();
        let mut warnings: Vec<SurfaceWarning> = Vec::new();

        for node in doc.nodes() {
            match node.name().value() {
                "language" => {
                    if language.is_some() {
                        return Err(SurfaceError::DuplicateLanguage {
                            span: span_of(node),
                        });
                    }
                    language = Some(Self::language_meta(node)?);
                }
                "tokens" => {
                    check_annotations(node, &[])?;
                    if let Some(children) = node.children() {
                        for child in children.nodes() {
                            tokens.push(self.token_decl(child)?);
                        }
                    }
                }
                "grammar" => {
                    check_annotations(node, &[])?;
                    if let Some(children) = node.children() {
                        for child in children.nodes() {
                            rules.push(self.rule_decl(child)?);
                        }
                    }
                }
                other => {
                    // Roadmap §5.1 principle 5's *"unknown sections are
                    // warnings (forward-compat)"*: the node is recorded
                    // and skipped, the walk continues, and the whole
                    // node — children included — is never interpreted
                    // (no [`SurfaceError::UnknownAnnotation`] gate runs
                    // inside a section this loader does not model).
                    warnings.push(SurfaceWarning::UnknownSection {
                        name: other.to_owned(),
                        span: span_of(node),
                    });
                }
            }
        }

        let language = language.ok_or(SurfaceError::MissingLanguage)?;
        Ok(GirDoc {
            language,
            tokens,
            rules,
            warnings,
        })
    }

    fn language_meta(node: &KdlNode) -> Result<LanguageMeta, SurfaceError> {
        let span = span_of(node);
        let name = node
            .entries()
            .iter()
            .find(|entry| entry.name().is_none())
            .ok_or(SurfaceError::MissingLanguageName { span })?;
        let KdlValue::String(name) = name.value() else {
            let name_span = ByteSpan::from(name.span());
            return Err(SurfaceError::BadValue {
                expected: "a language name string",
                span: name_span,
            });
        };
        check_annotations(node, &LANGUAGE_KEYS)?;
        let mut meta = LanguageMeta {
            name: name.clone(),
            version: String::new(),
            extensions: Vec::new(),
            unicode: false,
            dialects: Vec::new(),
            ir_min: None,
            ir_max: None,
            span,
        };
        if let Some(version) = prop(node, "version") {
            as_string(version)?.clone_into(&mut meta.version);
        }
        for extension in prop_all(node, "extension") {
            meta.extensions.push(as_string(extension)?.to_owned());
        }
        if let Some(unicode) = prop(node, "unicode") {
            meta.unicode = as_bool(unicode)?;
        }
        // The declared IR schema range (roadmap §5.1 principle 5: "The
        // IR has a schema version; packages declare `ir_min`/`ir_max`").
        // Absent keys mean no constraint — old documents load unchanged
        // against any schema (forward-compat); a declared range that
        // excludes the loader's [`gir_ir::SCHEMA_VERSION`] refuses at
        // the `language` node's span.
        meta.ir_min = Self::schema_bound(node, "ir-min")?;
        meta.ir_max = Self::schema_bound(node, "ir-max")?;
        let (lower, upper) = (meta.ir_min.unwrap_or(0), meta.ir_max.unwrap_or(u32::MAX));
        if !((lower..=upper).contains(&gir_ir::SCHEMA_VERSION)) {
            return Err(SurfaceError::SchemaRange {
                range: (lower, upper),
                actual: gir_ir::SCHEMA_VERSION,
                span,
            });
        }
        // Declared dialect names (roadmap §5.2's manifest / §5.4 row
        // 6): one comma-separated string entry, split on `,`. Empty
        // names are shape errors — the declared set is what rule gates
        // validate against.
        if let Some(entry) = prop(node, "dialects") {
            let span = ByteSpan::from(entry.span());
            let text = as_string(entry)?;
            for name in text.split(',') {
                let name = name.trim();
                if name.is_empty() {
                    return Err(SurfaceError::BadValue {
                        expected: "a comma-separated dialect list (no empty names)",
                        span,
                    });
                }
                meta.dialects.push(name.to_owned());
            }
        }
        Ok(meta)
    }

    /// One schema bound (`ir-min=`/`ir-max=`, roadmap §5.1 principle
    /// 5): a decimal u32 string entry. Absent = unbounded on that side.
    fn schema_bound(node: &KdlNode, key: &str) -> Result<Option<u32>, SurfaceError> {
        let Some(entry) = prop(node, key) else {
            return Ok(None);
        };
        let span = ByteSpan::from(entry.span());
        let text = as_string(entry)?;
        let bound = text
            .trim()
            .parse::<u32>()
            .map_err(|_| SurfaceError::BadValue {
                expected: "a decimal schema version (e.g. `ir-min=\"1\"`)",
                span,
            })?;
        Ok(Some(bound))
    }

    fn check_name(&mut self, name: &str, span: ByteSpan) -> Result<(), SurfaceError> {
        if RESERVED_MARKERS.contains(&name) {
            return Err(SurfaceError::ReservedName {
                name: name.to_owned(),
                span,
            });
        }
        if !self.names.insert(name.to_owned()) {
            return Err(SurfaceError::DuplicateName {
                name: name.to_owned(),
                span,
            });
        }
        Ok(())
    }

    fn token_decl(&mut self, node: &KdlNode) -> Result<TokenDecl, SurfaceError> {
        let span = span_of(node);
        let name_span = ByteSpan::from(node.name().span());
        let name = node.name().value().to_owned();
        self.check_name(&name, name_span)?;
        check_annotations(node, &TOKEN_KEYS)?;

        let args: Vec<&KdlEntry> = node
            .entries()
            .iter()
            .filter(|entry| entry.name().is_none())
            .collect();
        let kind = if let Some(kind_entry) = prop(node, "kind") {
            match as_string(kind_entry)? {
                "lit" | "re" => {
                    if args.len() != 1 {
                        return Err(SurfaceError::MissingArg {
                            expected: "kind=lit|re with exactly one match value",
                            span,
                        });
                    }
                    let text = as_string(args[0])?;
                    if matches!(kind_entry.value(), KdlValue::String(s) if s == "lit") {
                        TokenKindSurf::Lit {
                            text: text.to_owned(),
                        }
                    } else {
                        TokenKindSurf::Re {
                            regex: text.to_owned(),
                        }
                    }
                }
                other => {
                    return Err(SurfaceError::UnknownKind {
                        kind: other.to_owned(),
                        span: ByteSpan::from(kind_entry.span()),
                    });
                }
            }
        } else {
            // Shorthand: one quoted string argument is a literal.
            let [arg] = args.as_slice() else {
                return Err(SurfaceError::MissingArg {
                    expected: "kind=lit|re plus its match value, or one literal string",
                    span,
                });
            };
            TokenKindSurf::Lit {
                text: as_string(arg)?.to_owned(),
            }
        };

        let mut decl = TokenDecl {
            name,
            kind,
            node: false,
            trivia: false,
            index_bound: None,
            span,
            name_span,
        };
        if let Some(node_flag) = prop(node, "node") {
            decl.node = as_bool(node_flag)?;
        }
        if let Some(trivia) = prop(node, "trivia") {
            decl.trivia = as_bool(trivia)?;
        }
        if let Some(bound) = prop(node, "index-bound") {
            decl.index_bound = Some(as_string(bound)?.to_owned());
        }
        Ok(decl)
    }

    fn rule_decl(&mut self, node: &KdlNode) -> Result<RuleDecl, SurfaceError> {
        let span = span_of(node);
        let name_span = ByteSpan::from(node.name().span());
        let name = node.name().value().to_owned();
        self.check_name(&name, name_span)?;
        check_annotations(node, &RULE_KEYS)?;

        let kind_entry = prop(node, "kind").ok_or(SurfaceError::MissingArg {
            expected: "kind=alt|seq|sep",
            span,
        })?;
        let kind = match as_string(kind_entry)? {
            "alt" => self.alt_body(node)?,
            "seq" => self.seq_body(node)?,
            "sep" => self.sep_body(node)?,
            other => {
                return Err(SurfaceError::UnknownKind {
                    kind: other.to_owned(),
                    span: ByteSpan::from(kind_entry.span()),
                });
            }
        };

        let mut decl = RuleDecl {
            name,
            kind,
            node: flag(node, "node")?,
            reuse: flag(node, "reuse")?,
            wrap_error: flag(node, "wrap-error")?,
            allow_ambiguous: flag(node, "allow-ambiguous")?,
            sync: Self::token_list(node, "sync")?,
            insert: Self::token_list(node, "insert")?,
            cold: flag(node, "cold")?,
            fragile: flag(node, "fragile")?,
            margin: Self::margin(node)?,
            dialect: Self::dialect(node)?,
            pratt: None,
            span,
            name_span,
        };
        if let Some(pratt) = Self::pratt_hint(node)? {
            decl.pratt = Some(pratt);
        }
        Ok(decl)
    }

    /// A declared recovery token list (`sync=`/`insert=`, roadmap §5.4
    /// row 2): one comma-separated string entry, split on `,`. Empty
    /// names are shape errors here; unknown names and trivia tokens are
    /// reference-level errors surfaced by the IR lowering.
    fn token_list(node: &KdlNode, key: &str) -> Result<Vec<String>, SurfaceError> {
        let Some(entry) = prop(node, key) else {
            return Ok(Vec::new());
        };
        let span = ByteSpan::from(entry.span());
        let text = as_string(entry)?;
        let mut names = Vec::new();
        for name in text.split(',') {
            let name = name.trim();
            if name.is_empty() {
                return Err(SurfaceError::BadValue {
                    expected: if key == "sync" {
                        "a comma-separated sync token list (no empty names)"
                    } else {
                        "a comma-separated insert token list (no empty names)"
                    },
                    span,
                });
            }
            names.push(name.to_owned());
        }
        Ok(names)
    }

    /// A declared lookahead margin (`margin=25`, roadmap §5.4 row 3 /
    /// §5.3's incremental block `margin = 25`): one non-negative byte
    /// count — the recorded lookahead extent §7.7's reuse predicate
    /// consumes. A non-integer or out-of-range value is a shape error
    /// here (no silent default); the un-annotated rule keeps `None`,
    /// and the §5.4 default-inference column's lezer default applies
    /// at the host.
    fn margin(node: &KdlNode) -> Result<Option<u32>, SurfaceError> {
        let Some(entry) = prop(node, "margin") else {
            return Ok(None);
        };
        let span = ByteSpan::from(entry.span());
        let KdlValue::Integer(value) = entry.value() else {
            return Err(SurfaceError::BadValue {
                expected: "a non-negative lookahead margin (an integer byte count)",
                span,
            });
        };
        let margin = u32::try_from(*value).map_err(|_| SurfaceError::BadValue {
            expected: "a non-negative lookahead margin (0..=4294967295)",
            span,
        })?;
        Ok(Some(margin))
    }

    /// A rule's dialect gate (`dialect="lts"`, roadmap §5.4 row 6):
    /// one string name — the rule is active only when its dialect is
    /// selected. The name must reference a declared dialect; that
    /// reference-level check lands in the IR lowering (which knows the
    /// declared set with the rule's span).
    fn dialect(node: &KdlNode) -> Result<Option<String>, SurfaceError> {
        let Some(entry) = prop(node, "dialect") else {
            return Ok(None);
        };
        let span = ByteSpan::from(entry.span());
        let text = as_string(entry)?;
        if text.trim().is_empty() {
            return Err(SurfaceError::BadValue {
                expected: "a declared dialect name (no empty gate)",
                span,
            });
        }
        Ok(Some(text.to_owned()))
    }

    fn alt_body(&mut self, node: &KdlNode) -> Result<RuleKindSurf, SurfaceError> {
        let mut refs = Vec::new();
        for entry in positional(node) {
            let span = ByteSpan::from(entry.span());
            let name = as_bare(self.text, entry)?;
            refs.push((name.to_owned(), span));
        }
        if refs.is_empty() {
            return Err(SurfaceError::MissingArg {
                expected: "at least one alternative reference",
                span: span_of(node),
            });
        }
        Ok(RuleKindSurf::Alt { refs })
    }

    fn seq_body(&mut self, node: &KdlNode) -> Result<RuleKindSurf, SurfaceError> {
        let mut items: Vec<SeqEl> = Vec::new();
        for entry in positional(node) {
            let span = ByteSpan::from(entry.span());
            let KdlValue::String(value) = entry.value() else {
                return Err(SurfaceError::BadValue {
                    expected: "an identifier, a quoted literal, or a marker word",
                    span,
                });
            };
            let quoted = is_quoted(self.text, entry);
            if quoted {
                items.push(SeqEl {
                    item: ItemSurf::Lit {
                        text: value.clone(),
                    },
                    marker: None,
                    span,
                });
                continue;
            }
            if let Some(marker) = Marker::from_word(value) {
                let previous = items.last_mut().ok_or(SurfaceError::DanglingMarker {
                    marker: marker.word().to_owned(),
                    span,
                })?;
                if previous.marker.is_some() {
                    return Err(SurfaceError::DanglingMarker {
                        marker: marker.word().to_owned(),
                        span,
                    });
                }
                previous.marker = Some(marker);
                continue;
            }
            items.push(SeqEl {
                item: ItemSurf::Ref {
                    name: value.clone(),
                },
                marker: None,
                span,
            });
        }
        Ok(RuleKindSurf::Seq { items })
    }

    fn sep_body(&mut self, node: &KdlNode) -> Result<RuleKindSurf, SurfaceError> {
        let span = span_of(node);
        let element_entry = prop(node, "element").ok_or(SurfaceError::MissingArg {
            expected: "element=<rule name>",
            span,
        })?;
        let element_span = ByteSpan::from(element_entry.span());
        let element = as_bare(self.text, element_entry)?.to_owned();
        let separator_entry = prop(node, "separator").ok_or(SurfaceError::MissingArg {
            expected: "separator=<literal>",
            span,
        })?;
        let separator = as_string(separator_entry)?.to_owned();
        let allow_trailing = flag(node, "allow-trailing")?;
        Ok(RuleKindSurf::Sep(SepCfg {
            element,
            element_span,
            separator,
            allow_trailing,
        }))
    }

    fn pratt_hint(node: &KdlNode) -> Result<Option<gir_ir::PrattHint>, SurfaceError> {
        let lbp = match prop(node, "lbp") {
            Some(entry) => as_bp(entry)?,
            None => 0,
        };
        let explicit_rbp = match prop(node, "rbp") {
            Some(entry) => Some(as_bp(entry)?),
            None => None,
        };
        let assoc = match prop(node, "assoc") {
            Some(entry) => match as_string(entry)? {
                "left" => Some(gir_ir::Associativity::Left),
                "right" => Some(gir_ir::Associativity::Right),
                "none" => Some(gir_ir::Associativity::None),
                other => {
                    return Err(SurfaceError::BadPratt {
                        reason: format!("unknown associativity `{other}`"),
                        span: ByteSpan::from(entry.span()),
                    });
                }
            },
            None => None,
        };
        if lbp == 0 && explicit_rbp.is_none() && assoc.is_none() {
            return Ok(None);
        }
        if lbp == 0 {
            let span = prop(node, "lbp")
                .map_or_else(|| span_of(node), |entry| ByteSpan::from(entry.span()));
            return Err(SurfaceError::BadPratt {
                reason: "lbp must be at least 1 when a pratt hint is present".to_owned(),
                span,
            });
        }
        let assoc = assoc.unwrap_or(gir_ir::Associativity::Left);
        // The derived right binding power follows the descent engine's
        // documented infix encoding (`desc::InfixDesc`): left
        // associativity is `rbp = lbp + 1` (the same-level operator must
        // not join inside the right operand's climb), right/none is
        // `rbp = lbp`. An explicit `rbp=` on the surface overrides.
        let right_bp = explicit_rbp.unwrap_or(match assoc {
            gir_ir::Associativity::Left => lbp.saturating_add(1),
            gir_ir::Associativity::Right | gir_ir::Associativity::None => lbp,
        });
        Ok(Some(gir_ir::PrattHint {
            left_bp: lbp,
            right_bp,
            assoc,
        }))
    }
}

// ---------------------------------------------------------------------------
// Entry helpers
// ---------------------------------------------------------------------------

/// The byte span of a node (name through children).
pub(crate) fn span_of(node: &KdlNode) -> ByteSpan {
    ByteSpan::from(node.span())
}

/// All positional (unnamed) entries of a node.
pub(crate) fn positional(node: &KdlNode) -> impl Iterator<Item = &KdlEntry> {
    node.entries().iter().filter(|entry| entry.name().is_none())
}

/// A named property entry.
pub(crate) fn prop<'n>(node: &'n KdlNode, key: &str) -> Option<&'n KdlEntry> {
    node.entries()
        .iter()
        .find(|entry| entry.name().is_some_and(|name| name.value() == key))
}

/// All entries for a repeated property (`extension=... extension=...`).
fn prop_all<'n>(node: &'n KdlNode, key: &str) -> Vec<&'n KdlEntry> {
    node.entries()
        .iter()
        .filter(|entry| entry.name().is_some_and(|name| name.value() == key))
        .collect()
}

/// The §5.1 principle 5 annotation gate (*"unknown annotations are
/// errors"*): every named entry must be a key `keys` lists, or the load
/// refuses with [`SurfaceError::UnknownAnnotation`] at the entry's span.
/// Positional entries (the `language` name, token/rule match values)
/// never enter the gate.
fn check_annotations(node: &KdlNode, keys: &[&str]) -> Result<(), SurfaceError> {
    for entry in node.entries() {
        if let Some(name) = entry.name() {
            let key = name.value();
            if !keys.contains(&key) {
                return Err(SurfaceError::UnknownAnnotation {
                    name: key.to_owned(),
                    span: ByteSpan::from(entry.span()),
                });
            }
        }
    }
    Ok(())
}

/// A boolean property (default false).
fn flag(node: &KdlNode, key: &str) -> Result<bool, SurfaceError> {
    match prop(node, key) {
        Some(entry) => as_bool(entry),
        None => Ok(false),
    }
}

pub(crate) fn as_string(entry: &KdlEntry) -> Result<&str, SurfaceError> {
    match entry.value() {
        KdlValue::String(text) => Ok(text),
        _ => Err(SurfaceError::BadValue {
            expected: "a string",
            span: ByteSpan::from(entry.span()),
        }),
    }
}

fn as_bool(entry: &KdlEntry) -> Result<bool, SurfaceError> {
    match entry.value() {
        KdlValue::Bool(value) => Ok(*value),
        // KDL v2 has no bare boolean literals: `flag="true"` is the
        // canonical spelling (bare `true`/`false` are reserved words).
        KdlValue::String(text) => match text.as_str() {
            "true" => Ok(true),
            "false" => Ok(false),
            _ => Err(SurfaceError::BadValue {
                expected: "a boolean (\"true\" or \"false\")",
                span: ByteSpan::from(entry.span()),
            }),
        },
        _ => Err(SurfaceError::BadValue {
            expected: "a boolean (\"true\" or \"false\")",
            span: ByteSpan::from(entry.span()),
        }),
    }
}

fn as_bp(entry: &KdlEntry) -> Result<u8, SurfaceError> {
    match entry.value() {
        KdlValue::Integer(value) => u8::try_from(*value).map_err(|_| SurfaceError::BadPratt {
            reason: format!("binding power {value} outside 0..=255"),
            span: ByteSpan::from(entry.span()),
        }),
        _ => Err(SurfaceError::BadValue {
            expected: "an integer binding power",
            span: ByteSpan::from(entry.span()),
        }),
    }
}

/// Whether the entry's source slice starts with a quote (distinguishes
/// `"{"` from a bare identifier — both are `KdlValue::String`).
fn is_quoted(text: &str, entry: &KdlEntry) -> bool {
    text.as_bytes()
        .get(entry.span().offset())
        .is_some_and(|b| *b == b'"')
}

/// A bare (unquoted) identifier argument.
fn as_bare<'a>(text: &'a str, entry: &'a KdlEntry) -> Result<&'a str, SurfaceError> {
    if is_quoted(text, entry) {
        return Err(SurfaceError::BadValue {
            expected: "a bare identifier",
            span: ByteSpan::from(entry.span()),
        });
    }
    as_string(entry)
}
