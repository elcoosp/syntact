//! Surface → canonical IR lowering (issue 004): the separated-list sugar
//! and anonymous literals resolve into [`gir_ir`] elements.

use std::collections::HashMap;

use gir_ir::{Associativity, Element, Grammar, GrammarBuilder, TokenId};

use crate::doc::{GirDoc, ItemSurf, Marker, RuleKindSurf, TokenKindSurf};
use crate::error::{ByteSpan, SurfaceError, SurfaceWarning};

impl GirDoc {
    /// Lower into the canonical typed IR.
    ///
    /// # Errors
    /// [`SurfaceError::UnknownRef`] for references to undeclared names,
    /// [`SurfaceError::Ir`] for IR validation failures (empty grammar,
    /// duplicate names that slipped past the loader, empty alternatives).
    pub fn to_grammar(&self) -> Result<Grammar, SurfaceError> {
        let mut builder = GrammarBuilder::new(&self.language.name);
        builder.version(&self.language.version);
        for extension in &self.language.extensions {
            builder.extension(extension);
        }
        if self.language.unicode {
            builder.unicode();
        }
        // Declared dialects (roadmap §5.2's manifest / §5.4 row 6):
        // the set rule gates validate against.
        for dialect in &self.language.dialects {
            builder.dialect(dialect);
        }

        // Declared literal tokens double as the anonymous-literal dedup
        // table: `"{"` in a rule body reuses `lbrace` instead of minting
        // a duplicate token for the same text.
        let mut declared_lits: HashMap<String, TokenId> = HashMap::new();
        // Trivia token names — rejected as declared sync tokens (§5.4
        // row 2: the sync set is a stop set over clean-feed tokens).
        let mut trivia_names: std::collections::HashSet<String> = std::collections::HashSet::new();
        for token in &self.tokens {
            let id = match &token.kind {
                TokenKindSurf::Lit { text } => {
                    let id = builder.token_lit(&token.name, text);
                    if let Ok(id) = id {
                        declared_lits.insert(text.clone(), id);
                    }
                    id
                }
                TokenKindSurf::Re { regex } => builder.token_re(&token.name, regex),
            }
            .map_err(|err| SurfaceError::Ir {
                span: token.span,
                message: err.to_string(),
            })?;
            builder.set_node(id, token.node);
            builder.set_trivia(id, token.trivia);
            if token.trivia {
                trivia_names.insert(token.name.clone());
            }
            if let Some(bound) = &token.index_bound {
                builder.set_index_bound(id, bound);
            }
        }

        for rule in &self.rules {
            builder
                .declare_rule(&rule.name)
                .map_err(|err| SurfaceError::Ir {
                    span: rule.span,
                    message: err.to_string(),
                })?;
        }

        let mut literals = AnonLiterals {
            by_text: declared_lits,
            used_names: std::collections::HashSet::new(),
        };
        for rule in &self.rules {
            let id = builder
                .rule_id(&rule.name)
                .ok_or(SurfaceError::UnknownRef {
                    name: rule.name.clone(),
                    span: rule.name_span,
                })?;
            let body = Self::lower_kind(&rule.kind, &mut builder, &mut literals)?;
            builder.set_body(id, body);
            builder.set_node_rule(id, rule.node);
            builder.set_reuse(id, rule.reuse);
            builder.set_wrap_error(id, rule.wrap_error);
            builder.set_allow_ambiguous(id, rule.allow_ambiguous);
            // Declared sync set (roadmap §5.4 row 2 / §5.3's recovery
            // block): names resolve against the token table, trivia is
            // rejected (the clean feed never carries it — a trivia sync
            // site could never fire), and the declared list wins over
            // the FOLLOW inference in `descent-lower`.
            if !rule.sync.is_empty() {
                let tokens =
                    resolve_clean_tokens(&rule.sync, &builder, &trivia_names, rule.span, "sync")?;
                builder.add_sync(id, &tokens);
            }
            // Declared insertion candidates (roadmap §5.4 row 2 /
            // §5.3's `insert=[true, false, null]`): the same clean-feed
            // discipline — trivia never renders into the source, so a
            // trivia marker could never fire. The declared list wins
            // over the generic missing-marker default in the engine and
            // the emitted parser.
            if !rule.insert.is_empty() {
                let tokens = resolve_clean_tokens(
                    &rule.insert,
                    &builder,
                    &trivia_names,
                    rule.span,
                    "insert",
                )?;
                builder.set_insert(id, tokens);
            }
            if rule.cold {
                builder.set_cold(id, true);
            }
            if rule.fragile {
                builder.set_fragile(id, true);
            }
            // Declared lookahead margin (roadmap §5.4 row 3 / §5.3's
            // incremental block): the recorded lookahead extent §7.7's
            // reuse predicate consumes. The declared value rides the
            // descriptors into the gate and the emitted crate's
            // `RULE_MARGINS` export; absent keeps `None` — the §5.4
            // default-inference column's lezer default applies at the
            // host.
            if let Some(margin) = rule.margin {
                builder.set_margin(id, margin);
            }
            // Dialect gate (roadmap §5.4 row 6): the name must
            // reference a declared dialect — the gate is a reference,
            // and the surface has the span for a precise error.
            if let Some(dialect) = &rule.dialect {
                if !self
                    .language
                    .dialects
                    .iter()
                    .any(|declared| declared == dialect)
                {
                    return Err(SurfaceError::Ir {
                        span: rule.span,
                        message: format!(
                            "rule `{}` gates on dialect `{dialect}`, which the language does not declare (dialects=…)",
                            rule.name
                        ),
                    });
                }
                builder.set_dialect_rule(id, dialect);
            }
            if let Some(pratt) = rule.pratt {
                builder.set_pratt(id, pratt);
            }
            if matches!(rule.kind, RuleKindSurf::Sep(_)) {
                builder.set_list(id, true);
            }
        }

        builder.finish().map_err(|err| SurfaceError::Ir {
            span: ByteSpan::empty(0),
            message: err.to_string(),
        })
    }

    fn lower_kind(
        kind: &RuleKindSurf,
        builder: &mut GrammarBuilder,
        literals: &mut AnonLiterals,
    ) -> Result<Element, SurfaceError> {
        match kind {
            RuleKindSurf::Alt { refs } => {
                let mut branches = Vec::with_capacity(refs.len());
                for (name, span) in refs {
                    branches.push(resolve(name, *span, builder)?);
                }
                Ok(GrammarBuilder::alt(branches))
            }
            RuleKindSurf::Seq { items } => {
                let mut elements: Vec<Element> = Vec::with_capacity(items.len());
                for item in items {
                    let element = match &item.item {
                        ItemSurf::Ref { name } => resolve(name, item.span, builder)?,
                        ItemSurf::Lit { text } => Element::Token(literals.literal(text, builder)?),
                    };
                    match item.marker {
                        None => elements.push(element),
                        Some(marker) => {
                            // Markers bind backward: the loader attached
                            // the marker word to this very item, so the
                            // item's own element gets wrapped.
                            elements.push(wrap(marker, element));
                        }
                    }
                }
                Ok(GrammarBuilder::seq(elements))
            }
            RuleKindSurf::Sep(cfg) => {
                let element = resolve(&cfg.element, cfg.element_span, builder)?;
                let separator = Element::Token(literals.literal(&cfg.separator, builder)?);
                // element (separator element)* [separator] — the
                // separated-list sugar (issue 004).
                let mut parts = vec![
                    element.clone(),
                    GrammarBuilder::rep0(GrammarBuilder::seq(vec![separator.clone(), element])),
                ];
                if cfg.allow_trailing {
                    parts.push(GrammarBuilder::opt(GrammarBuilder::seq(vec![separator])));
                }
                Ok(GrammarBuilder::seq(parts))
            }
        }
    }
}

/// Resolve a surface reference: rules first, then tokens.
fn resolve(name: &str, span: ByteSpan, builder: &GrammarBuilder) -> Result<Element, SurfaceError> {
    if let Some(id) = builder.rule_id(name) {
        return Ok(Element::Rule(id));
    }
    if let Some(id) = builder.token_id(name) {
        return Ok(Element::Token(id));
    }
    Err(SurfaceError::UnknownRef {
        name: name.to_owned(),
        span,
    })
}

/// Resolve a declared recovery token list (`sync=`/`insert=`) against
/// the token table, rejecting trivia tokens (`what` names the
/// annotation in the error message). Declaration order is preserved —
/// for `insert=` it is the marker priority (the first candidate
/// materializes).
fn resolve_clean_tokens(
    names: &[String],
    builder: &GrammarBuilder,
    trivia_names: &std::collections::HashSet<String>,
    span: ByteSpan,
    what: &str,
) -> Result<Vec<TokenId>, SurfaceError> {
    let mut tokens = Vec::with_capacity(names.len());
    for name in names {
        let id = builder.token_id(name).ok_or(SurfaceError::UnknownRef {
            name: name.clone(),
            span,
        })?;
        if trivia_names.contains(name) {
            return Err(SurfaceError::Ir {
                span,
                message: format!(
                    "{what} token `{name}` is trivia — the clean feed never carries it"
                ),
            });
        }
        tokens.push(id);
    }
    Ok(tokens)
}

fn wrap(marker: Marker, element: Element) -> Element {
    match marker {
        Marker::Opt => GrammarBuilder::opt(element),
        Marker::Rep => GrammarBuilder::rep0(element),
        Marker::Rep1 => GrammarBuilder::rep1(element),
        Marker::And => GrammarBuilder::and(element),
        Marker::Not => GrammarBuilder::not(element),
    }
}

/// Anonymous literal tokens: `Text → TokenId`, deterministic names.
#[derive(Default)]
struct AnonLiterals {
    by_text: HashMap<String, TokenId>,
    used_names: std::collections::HashSet<String>,
}

impl AnonLiterals {
    fn literal(
        &mut self,
        text: &str,
        builder: &mut GrammarBuilder,
    ) -> Result<TokenId, SurfaceError> {
        if let Some(&id) = self.by_text.get(text) {
            return Ok(id);
        }
        let base = format!("lit_{}", escape_name(text));
        let mut name = base.clone();
        let mut suffix = 1u32;
        while self.used_names.contains(&name) {
            suffix += 1;
            name = format!("{base}_{suffix}");
        }
        self.used_names.insert(name.clone());
        let id = builder
            .token_lit(&name, text)
            .map_err(|err| SurfaceError::Ir {
                span: ByteSpan::empty(0),
                message: err.to_string(),
            })?;
        self.by_text.insert(text.to_owned(), id);
        Ok(id)
    }
}

fn escape_name(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            out.push(ch);
        } else if ch == '-' {
            out.push_str("dash");
        } else {
            out.push('_');
        }
    }
    if out.is_empty() {
        out.push('_');
    }
    out
}

/// Convenience: load KDL text and lower straight to IR, surfacing the
/// load's non-fatal findings (roadmap §5.1 principle 5's *"unknown
/// sections are warnings"*) beside the grammar.
///
/// # Errors
/// Anything [`crate::load`] or [`crate::doc::GirDoc::to_grammar`] reports.
pub fn load_grammar_with_warnings(
    text: &str,
) -> Result<(Grammar, Vec<SurfaceWarning>), SurfaceError> {
    let doc = crate::load(text)?;
    let warnings = doc.warnings.clone();
    let grammar = doc.to_grammar()?;
    Ok((grammar, warnings))
}

/// Convenience: load KDL text and lower straight to IR.
///
/// Callers that also want the load's non-fatal findings
/// ([`SurfaceWarning`]) use [`load_grammar_with_warnings`].
///
/// # Errors
/// Anything [`crate::load`] or [`crate::doc::GirDoc::to_grammar`] reports.
pub fn load_grammar(text: &str) -> Result<Grammar, SurfaceError> {
    crate::load(text)?.to_grammar()
}

/// Which associativity a rule carries (used by render/tests).
#[must_use]
pub fn assoc_word(assoc: Associativity) -> &'static str {
    match assoc {
        Associativity::Left => "left",
        Associativity::Right => "right",
        Associativity::None => "none",
    }
}
