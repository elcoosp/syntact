//! Grammar descriptors (issue 023): the grammar as data. A [`Desc`] is a
//! dense rule table; rule bodies are [`Pat`] combinators; expressions
//! reference [`PrattDesc`] tables by id. Descriptors are the codegen
//! input shape (issue 015 emits tables from exactly this data) — the
//! interpreter and the generated parser must agree by construction.

/// A node-wrapping pattern: `Node(kind, inner)` emits
/// `Start(kind) … Finish` around `inner`.
#[derive(Debug, Clone)]
pub enum Pat {
    /// Match one token of `kind` from the feed (emits a Token event).
    Tok(u16),
    /// Match all children in order; first mismatch rolls the whole
    /// sequence back.
    Seq(Vec<Pat>),
    /// Try children in order; the first match commits. All failing rolls
    /// the alternative back.
    Alt(Vec<Pat>),
    /// Optional child: on mismatch, match empty (zero-width).
    Opt(Box<Pat>),
    /// Zero-or-more children. An iteration that consumes no token breaks
    /// the loop (the progress guarantee — recovery never spins).
    Rep(Box<Pat>),
    /// Wrap `inner` in a node of `kind`.
    Node(u16, Box<Pat>),
    /// Delegate to rule `id` (its node kind + mode hook apply).
    Rule(u16),
    /// Run the Pratt expression table `id` (binding-power climbing).
    Expr(u16),
    /// LL(1) dispatch guard: match `pat` only when the current feed token
    /// is `tok` (without consuming it) — how generated descent selects
    /// rule alternatives without backtracking past tokens.
    Peek {
        /// The required lookahead token kind.
        tok: u16,
        /// The guarded pattern.
        pat: Box<Pat>,
    },
    /// FIRST-set dispatch guard: match `pat` only when the current feed
    /// token is one of `toks` (without consuming) — the multi-token form
    /// of [`Pat::Peek`], driving optional/repeated lists (e.g. array
    /// elements) without speculatively entering self-recovering rules.
    PeekSet {
        /// The FIRST-set lookahead token kinds.
        toks: Vec<u16>,
        /// The guarded pattern.
        pat: Box<Pat>,
    },
    /// Recovery step (issue 023 v0; calibrated in issue 026): emit an
    /// error + ERROR node around the offending token (empty at EOF) and
    /// consume it — always "matches", guaranteeing forward progress.
    Recover,
}

/// One rule of a descriptor grammar.
#[derive(Debug, Clone)]
pub struct RuleDesc {
    /// The node kind emitted for this rule.
    pub node_kind: u16,
    /// The rule body.
    pub body: Pat,
    /// Token kinds recovery must never consume (the enclosing closers) —
    /// the sync set; calibration is issue 026.
    pub sync: Vec<u16>,
    /// Declared insertion candidates (roadmap §5.4 row 2 / §5.3's
    /// `insert=[…]`): the tokens a missing-item recovery site inside
    /// this rule may materialize, author order = priority (the first
    /// candidate becomes the typed zero-width marker). Empty keeps the
    /// generic [`runtime_core::MISSING_KIND`] sentinel default.
    pub insert: Vec<u16>,
    /// Speculative-parse boundary (`fragile="true"`, roadmap §5.4 row
    /// 3 / issue 030): §7.7's `!is_fragile` reuse predicate — hosts
    /// refusing incremental reuse for the rule's regions consult the
    /// flag (the emitted crate exports the annotated kinds in
    /// `FRAGILE_RULE_KINDS`).
    pub fragile: bool,
    /// Declared reuse boundary (`reuse="true"`, roadmap §5.4 row 3 /
    /// §5.3's incremental block "objects/arrays are worth reusing"):
    /// §6.1 pass 9's reuse-boundary selection — hosts keying
    /// subtree-reuse bookkeeping on declared boundaries consult the
    /// flag (the emitted crate exports the annotated kinds in
    /// `REUSE_RULE_KINDS`). The interpreter ignores it (the selection
    /// is a host-side reuse concern); the codegen-rust emitter
    /// consumes it.
    pub reuse: bool,
    /// Declared lookahead margin (`margin=25`, roadmap §5.4 row 3 /
    /// §5.3's incremental block): how far past a region's own tokens
    /// the rule's parse may peek — the recorded lookahead extent §7.7's
    /// reuse predicate consumes (`end + recorded_lookahead_margin <
    /// fragment.to`). Hosts refusing incremental reuse for a region
    /// within the peeked window consult the extent (the emitted crate
    /// exports the annotated `(kind, extent)` pairs in `RULE_MARGINS`).
    /// `None` = no declared margin — the §5.4 default-inference
    /// column's lezer default applies at the host when it records
    /// margins at all.
    pub margin: Option<u32>,
    /// The mode monomorphization pin: the lexer mode (issue 022) this
    /// rule's region is scanned in, if the grammar is modal.
    pub mode_hook: Option<u16>,
}

/// A Pratt expression table (issue 023): atoms, prefix/postfix unary
/// mix-ins and infix binary operators with binding powers.
#[derive(Debug, Clone)]
pub struct PrattDesc {
    /// The bare atom pattern (operands) — must emit a self-contained
    /// (balanced) event span, e.g. `Node(NUM, Tok(INT))`.
    pub atom: Pat,
    /// Transparent group `(open, close)` (parenthesized sub-expressions):
    /// no node of its own — the inner climb's shape stands for the group.
    pub group: Option<(u16, u16)>,
    /// Prefix unaries: `Start(node) token operand Finish`.
    pub prefix: Vec<UnaryDesc>,
    /// Postfix unaries: `Start(node) operand token Finish`.
    pub postfix: Vec<UnaryDesc>,
    /// Infix binaries: `Start(node) lhs token rhs Finish` with
    /// `(left, right)` binding powers — `right == left + 1` encodes
    /// left associativity, `right == left` right associativity.
    pub infix: Vec<InfixDesc>,
}

/// A prefix or postfix unary descriptor.
#[derive(Debug, Clone, Copy)]
pub struct UnaryDesc {
    /// The operator token kind.
    pub token: u16,
    /// The node kind wrapping operator + operand.
    pub node: u16,
    /// Binding power handed to the operand climb.
    pub bp: u8,
}

/// An infix binary descriptor.
#[derive(Debug, Clone, Copy)]
pub struct InfixDesc {
    /// The operator token kind.
    pub token: u16,
    /// Left binding power (minimum to keep climbing on the left).
    pub lbp: u8,
    /// Right binding power (minimum for the right operand) — the
    /// associativity encoding.
    pub rbp: u8,
    /// The node kind wrapping `lhs op rhs`.
    pub node: u16,
}

/// A descriptor grammar: dense rules + expression tables.
#[derive(Debug, Clone)]
pub struct Desc {
    /// Rules, dense by id (`Pat::Rule(id)` indexes this).
    pub rules: Vec<RuleDesc>,
    /// Pratt tables, dense by id (`Pat::Expr(id)` indexes this).
    pub exprs: Vec<PrattDesc>,
    /// The start pattern (the document shape — emitted without a
    /// wrapping node, mirroring the no-implicit-root contract).
    pub start: Pat,
}

impl Desc {
    /// The rule for `id` (panics on an out-of-bounds id — descriptors are
    /// built by the pack, validated at construction).
    ///
    /// # Panics
    /// When `id >= rules.len()`.
    #[must_use]
    pub fn rule(&self, id: u16) -> &RuleDesc {
        &self.rules[usize::from(id)]
    }

    /// The Pratt table for `id`.
    ///
    /// # Panics
    /// When `id >= exprs.len()`.
    #[must_use]
    pub fn expr(&self, id: u16) -> &PrattDesc {
        &self.exprs[usize::from(id)]
    }

    /// The FIRST set of `pat`: every token kind that can begin a match
    /// (roadmap §7.5's expected-set source for the descent backend —
    /// the analogue of the shadow automaton's per-state shiftable set).
    /// Over-approximates where nullability is hard (a revisited rule is
    /// treated as nullable to keep the walk terminating on self-
    /// referencing bodies); an over-approximated expected set can only
    /// widen a diagnostic, never misreport a match.
    #[must_use]
    pub fn first_set(&self, pat: &Pat) -> runtime_core::diagnostic::TokenSet {
        let mut visited = std::collections::BTreeSet::new();
        self.first_set_rec(pat, &mut visited)
    }

    /// FIRST-set walk with a visited-rule guard (`Pat::Rule` cycles).
    fn first_set_rec(
        &self,
        pat: &Pat,
        visited: &mut std::collections::BTreeSet<u16>,
    ) -> runtime_core::diagnostic::TokenSet {
        let mut set = runtime_core::diagnostic::TokenSet::EMPTY;
        match pat {
            Pat::Tok(kind) => set.insert(*kind),
            Pat::Seq(items) => {
                for item in items {
                    set.union(&self.first_set_rec(item, visited));
                    if !self.nullable_rec(item, visited) {
                        break;
                    }
                }
            }
            Pat::Alt(alternatives) => {
                for alternative in alternatives {
                    set.union(&self.first_set_rec(alternative, visited));
                }
            }
            Pat::Opt(inner) | Pat::Rep(inner) | Pat::Node(_, inner) => {
                let inner_set = self.first_set_rec(inner, visited);
                set.union(&inner_set);
            }
            Pat::Rule(id) => {
                if visited.insert(*id) {
                    let body = &self.rule(*id).body;
                    set.union(&self.first_set_rec(body, visited));
                    visited.remove(id);
                }
            }
            Pat::Expr(id) => {
                let table = self.expr(*id);
                set.union(&self.first_set_rec(&table.atom, visited));
                for unary in table.prefix.iter().chain(table.postfix.iter()) {
                    set.insert(unary.token);
                }
                if let Some((open, _)) = table.group {
                    set.insert(open);
                }
            }
            Pat::Peek { tok, .. } => set.insert(*tok),
            Pat::PeekSet { toks, .. } => {
                for tok in toks {
                    set.insert(*tok);
                }
            }
            // A recovery step has no expectation of its own — it fires
            // precisely because nothing expected matched.
            Pat::Recover => {}
        }
        set
    }

    /// Whether `pat` can match empty (the FIRST-set walk's continuation
    /// rule for `Seq` items). Revisited rules count as nullable so a
    /// self-referencing body cannot loop the walk.
    fn nullable_rec(&self, pat: &Pat, visited: &mut std::collections::BTreeSet<u16>) -> bool {
        match pat {
            Pat::Tok(_) | Pat::Peek { .. } | Pat::PeekSet { .. } | Pat::Recover | Pat::Expr(_) => {
                false
            }
            Pat::Opt(_) | Pat::Rep(_) => true,
            Pat::Node(_, inner) => self.nullable_rec(inner, visited),
            Pat::Seq(items) => items.iter().all(|item| self.nullable_rec(item, visited)),
            Pat::Alt(alternatives) => alternatives
                .iter()
                .any(|alt| self.nullable_rec(alt, visited)),
            Pat::Rule(id) => {
                if !visited.insert(*id) {
                    return true;
                }
                let body = &self.rule(*id).body;
                let nullable = self.nullable_rec(body, visited);
                visited.remove(id);
                nullable
            }
        }
    }
}
