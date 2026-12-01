<div align="center">
  <img src="https://cdn.jsdelivr.net/gh/elcoosp/syntact@main/docs/logo.png" alt="Syntact Logo" width="300"/>
  <p>
    <strong>A staged parser toolkit where grammars, language packs, and editors share one lossless event protocol.</strong><br/>
    Grammar packages written in a KDL surface (<code>.gir</code>) are loaded into a typed IR, compiled through a lexer
    generator and an LR(1) shadow automaton, and classified for determinism before any parser runs.
    Language packs for JSON, TOML, Python, TypeScript, Rust, C, SQL, INI, CSV, and Markdown emit the same
    packed event stream, so trees, repair planning, incremental reuse, queries, and the language servers are
    all consumers of one protocol. Built for Rust tooling authors who need byte-faithful parsing with
    editor-grade behavior: every pack is gated on losslessness, and the cookbook recipes are compiled and
    executed by the workspace test suite.
  </p>
  <p>
    <a href="https://github.com/elcoosp/syntact/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/elcoosp/syntact/ci.yml?style=flat-square&label=CI" alt="CI"/></a>
    <a href="https://github.com/elcoosp/syntact/blob/main/Cargo.toml"><img src="https://img.shields.io/badge/version-1.1.0-3D6CDB?style=flat-square" alt="version 1.1.0"/></a>
    <a href="https://github.com/elcoosp/syntact/blob/main/Cargo.toml"><img src="https://img.shields.io/badge/MSRV-1.85-663399?style=flat-square" alt="MSRV 1.85"/></a>
    <a href="https://doc.rust-lang.org/edition-guide/"><img src="https://img.shields.io/badge/rust-edition%202024-DEA584?style=flat-square" alt="Rust edition 2024"/></a>
    <a href="https://github.com/elcoosp/syntact/actions/workflows/ci.yml"><img src="https://img.shields.io/badge/clippy-pedantic%20%7C%20zero%20warnings-8A2BE2?style=flat-square" alt="clippy pedantic, zero warnings"/></a>
    <a href="https://github.com/elcoosp/syntact/blob/main/Cargo.toml"><img src="https://img.shields.io/badge/unsafe-forbidden-CB3837?style=flat-square" alt="unsafe forbidden"/></a>
    <a href="https://github.com/elcoosp/syntact/blob/main/docs/api-snapshot.md"><img src="https://img.shields.io/badge/API-snapshot%20pinned-00A4A4?style=flat-square" alt="API snapshot pinned"/></a>
  </p>
</div>

<p align="center">
  <a href="#quickstart">Quickstart</a> • <a href="#features">Features</a> • <a href="#how-it-works">How it works</a> • <a href="#usage">Usage</a> • <a href="#status">Status</a> • <a href="#learn-more">Learn more</a>
</p>

## Quickstart

Prerequisite: Rust 1.85 or newer (`rust-version = "1.85"`, edition 2024). No other tooling needed.

The fastest first win is the CLI: clone the repo, hand it the JSON grammar below, and watch the compiler
front half run. Save this as `json.gir` (the canonical grammar fixture from `crates/cli/tests/cli.rs`):

```bash
cat > json.gir <<'EOF'
language "json" version="1.0.0" extension="json"

tokens {
    number  kind=re "[0-9]+" node="true"
    string  kind=re "\"[^\"\\\\]*\"" node="true" index-bound="\""
    lbrace  kind=lit "{"
    rbrace  kind=lit "}"
    lbrack  kind=lit "["
    rbrack  kind=lit "]"
    colon   kind=lit ":"
    comma   kind=lit ","
    ws      kind=re "[ \\t\\r\\n]+" trivia="true"
}

grammar {
    value      kind=alt object array string number
    object     kind=seq lbrace pair-list rbrace node="true" reuse="true"
    pair-list  kind=sep element=pair separator="," allow-trailing="true"
    pair       kind=seq string colon value
    array      kind=seq lbrack value-list rbrack
    value-list kind=sep element=value separator=","
}
EOF
```

Then drive the pipeline:

```bash
git clone https://github.com/elcoosp/syntact && cd syntact
cargo run -p syntact -- check json.gir
# grammar `json` v1.0.0: 9 tokens, 6 rules — ok
cargo run -p syntact -- build json.gir
# per-stage stats: lexer DFA states, LR(1) shadow states, determinism verdicts
cargo run -p syntact -- conflicts json.gir
# all reachable rules deterministic (descent/pratt)
```

As a library, add the JSON pack and the runtime to your `Cargo.toml`:

```toml
[dependencies]
packs-json = { git = "https://github.com/elcoosp/syntact" }
runtime-core = { git = "https://github.com/elcoosp/syntact" }
```

Parse anything and get a lossless tree back — malformed input never fails structurally, it produces
`ERROR` nodes and a diagnostic count:

```rust
use std::sync::Arc;

use runtime_core::input::Source;
use runtime_core::tree::GreenNode;

fn main() {
    let source = r#"{"name": "syntact", "n": 42}"#;
    let tree: Arc<GreenNode> = packs_json::parse(source).expect("lossless parse");

    // Rendering the tree reproduces the source byte-for-byte.
    let input = Source::from_str_unchecked(source);
    assert_eq!(tree.render(&input), source);
    println!("parsed and rendered byte-for-byte");
}
```

> [!TIP]
> These snippets are not decorative: every cookbook recipe in `docs/cookbook/recipes/` is
> `include!`d and executed by `crates/cli/tests/docs_sync.rs`, which also checks that every code
> block in the book matches a recipe. The docs cannot rot.

## Features

- **Lossless by construction.** Parsers emit a flat 8-byte event stream (`Start`/`Token`/`Error`/`Finish`);
  trivia never rides token events, and the green tree built from the stream renders the source
  byte-for-byte — gated per pack by `syntact conformance` and differential oracles.
- **Deterministic error recovery.** A canonical LR(1) shadow automaton supplies parse states and expected
  sets to a CPCT+-shaped repair planner that uses a work budget instead of a wall clock; repairs apply as
  grammar-derived sync sets and wrap damage in `ERROR` nodes. `syntact trace` prints the repair ops per region.
- **Incremental reparsing.** The reuse engine relexes only the damaged margin window on single-token edits
  and guarantees a result indistinguishable from a fresh lex of the new source. The §7.7 state gate consumes
  the ADR-005 parse-state stamps: every survivor's recorded shadow-automaton state must match a fresh walk,
  so grammar-revision drift refuses reuse instead of trusting stale annotations. The §5.4 row 3 boundary
  data ride the region seam: `reuse="true"` declares the boundaries hosts key subtree-reuse bookkeeping on
  (a region rooted outside them reparses fresh — §6.1 pass 9's selection), `fragile="true"` regions never
  reuse, and a `margin=25` region refuses reuse when an edit intrudes into its peeked window.
- **Embedded-language injection.** The pack registry switches Markdown code-fence regions to the pack their
  info string names (§16.C.2's per-region grammar switch): each region parses with its own lossless parser in
  its own kind space, and unregistered languages stay host text. The context-hash half is wired too: a
  region's incremental reparse is keyed on the pack the switch resolved (`ContextHash::region` + the engine's
  region gate), so a fence retyped to another pack refuses region reuse across the kind-space switch — lezer's
  strict context-hash discipline (§2.8) — while equal keys reuse the stream like the plain edit.
- **Queries over the same stream.** A tree-sitter-shaped query compiler and streaming matcher bind captures
  against any pack: `(pair (string) @key (number) @val)` compiles once and matches a packed event stream.
- **A typed seam for every pack.** The §8 `Language` trait is the pack-facing public API: identity
  (`NAME`), the runtime compatibility tag (`AbiTag` — §9.5's "semver + `AbiTag` (compile-time check)"
  contract, enforced by a pack-side `const` pin, so a pack built against a foreign runtime ABI refuses to
  compile), and the parse behind the structural `fn(&str) -> Result<Arc<GreenNode>, String>` entry. The
  canonical registry builds its roster through `PackEntry::for_language`, and emitted crates carry the same
  impl with `GRAMMAR_NAME`/`GRAMMAR_VERSION`/`RUNTIME_ABI` tags (§4.3's `lib.rs` row).
- **Two language servers, one binary.** `syntact lsp` serves `.gir` grammar authoring (completion, hover,
  rename with stable IDs, conflict squiggles); `syntact pack-lsp` serves diagnostics, document symbols,
  folding ranges, semantic tokens, document highlights, and selection
  ranges for all ten pack languages — LSP 3.17 over stdio,
  std-only, with document open and didChange measured at ~1.1 ms on a ~25 KiB JSON fixture
  (`docs/book/pack-lsp.md`).
- **Grammars compile to parsers.** `descent-lower` closes the compiler
  loop: a `.gir` grammar lowers deterministically into the descent
  descriptors the engine executes — dense kind space, FIRST/FOLLOW
  LL(1) dispatch guards, transparent-rule inlining, pratt precedence
  tables — parity-tested against the hand-written JSON pack, with
  dhat-pinned allocation budgets and a head-to-head criterion suite.
  Forms the v0 lowering cannot express are named refusals, never
  silent mis-lowerings.
- **Packages, not just files.** A grammar may be a §5.2 package directory — `manifest.kdl`
  (metadata, capabilities, opt-level, dialects) beside `grammar.kdl`/`tokens.kdl` and the
  optional section files — and every grammar command (`check`, `build`, `conflicts`,
  `test-all`) takes it as-is: the manifest's identity is enforced against the `language`
  node, its dialects extend the declared set, each file's contribution is recorded, and
  the package lowers to exactly the IR the equivalent single document produces. The
  package's `queries/*.scm-q` patterns validate against the grammar at build time (§7.8):
  a typo'd kind refuses by file and byte, before any parser runs. The package's
  `corpus/` directory is its declared conformance corpus (§5.2's *"corpus/ — conformance
  cases (+ expectations)"*, the harness's issue-017 format): `test-all` runs its cases
  through the §7.4 oracle when no documents are given — each case's `tolerated N` line
  enforced as its budget — and `conflicts`' ambiguity heatmap profiles the same cases.
- **Budgets that run with the tests.** Criterion benches and dhat allocation-budget tests live in
  `crates/bench` and execute under `cargo test --workspace`; the workspace forbids `unsafe` code and
  enforces `missing_docs` and pedantic clippy at zero warnings.

## How it works

The compiler front half turns a `.gir` grammar package into compiler artifacts: `gir-syntax` loads the KDL
surface into the typed IR of `gir-ir`; `lexgen` compiles token regexes through NFA to a DFA with mode
support; `lr-shadow` builds the canonical LR(1) automaton; `gir-analysis` computes FIRST/FOLLOW fixpoints
and per-rule determinism verdicts; `gir-transform` lowers Pratt hints and applies factoring and inlining;
and `codegen-rust` emits O(1) tables for table-fallback regions. The runtime half consumes those artifacts:
`descent` is the descriptor-driven descent + Pratt backend, and every pack ships a reference parser that
emits the same event protocol into `runtime-core`. Downstream, `recovery` plans repairs from the shadow
automaton, and the tree builder, incremental engine, query matcher, structural index, and language servers
are all just sinks over one stream.

```mermaid
flowchart LR
    GIR["grammar.gir<br/>(KDL surface)"] --> SYNTAX["gir-syntax<br/>KDL loader"]
    SYNTAX --> IR["gir-ir<br/>typed grammar IR"]
    IR --> LOWER["descent-lower<br/>grammar to descriptors"]
    IR --> LEX["lexgen<br/>regex to NFA to DFA"]
    IR --> SHADOW["lr-shadow<br/>LR(1) shadow automaton"]
    IR --> ANALYSIS["gir-analysis<br/>determinism report"]
    IR --> TRANSFORM["gir-transform<br/>Pratt hints, factoring"]
    LOWER --> DESCENT["descent<br/>descent + Pratt backend"]
    SHADOW --> RECOVERY["recovery<br/>repair planner"]
    PACKS["packs/*<br/>reference parsers"] --> EVENTS["runtime-core<br/>8-byte event stream"]
    DESCENT --> EVENTS
    EVENTS --> TREE["green tree<br/>structural sharing"]
    TREE --> INCREMENTAL["incremental"]
    TREE --> QUERY["query"]
    TREE --> INDEX["structural-index"]
    TREE --> PACKLSP["lsp<br/>pack-lsp"]
    GIR -.-> GRAMLSP["lsp<br/>grammar LSP"]
```

## Usage

### CLI

All subcommands run against the real pipeline (`crates/cli/src/lib.rs`); exit codes are 0 for ok,
1 for a negative verdict, 2 for usage or IO errors.

| Command | What it does |
|---|---|
| `syntact check <FILE>` | Validate a `.gir` grammar (KDL to IR) or check a document through the pack its extension selects (`--pack` overrides; stdin defaults to JSON); a grammar may be a §5.2 package directory (`manifest.kdl` + `grammar.kdl` + the optional section files — the manifest identity line prints, the `queries/*.scm-q` patterns validate at build time); a grammar also prints the §6.2 determinism score — the load verdict stays the exit code |
| `syntact build <GRAMMAR.gir> [-o <DIR>]` | Compile the front half: loader, lexer DFA, LR(1) shadow, token-class inference (§6.1 pass 7); prints per-stage stats. `<GRAMMAR.gir>` may be a §5.2 package directory (see `check`). With `-o <DIR>`, emit a standalone compiling Rust parser crate (the codegen-rust descent backend) |
| `syntact conflicts <GRAMMAR.gir> [FILES…]` | Determinism report: the §6.2 determinism score over the reachable productions, per-rule backend classification, every LL(1) conflict site, and the §6.2 ambiguity marks — automaton conflicts attributed to rules with their two counter-example derivations and the suggested fix (pratt / factoring / island); `@allow_ambiguous` regions are accepted as GLR island candidates. With corpus documents, the §6.2 ambiguity heatmap rides along: per-rule conflict density over the corpus profile (the table driver's conflict-state decisions per document; unprofiled rows are latent ambiguity) — the documents come from the FILE arguments, or from a §5.2 package's declared `corpus/` when none are given |
| `syntact conformance <FILES…> [--pack <PACK>]` | Gate `render(parse(x)) == x` over documents through a registered pack (default `json`) |
| `syntact metrics [--json]` | The §11.3 per-pack conformance snapshot: every registered pack's embedded corpus through the four conformance gates — conformance, losslessness, determinism, and recovery-budget rates, published as `docs/metrics/pack-metrics.md` (regen: `SYNTACT_REGEN_METRICS=1 cargo test -p cli --test pack_metrics`); `--json` for machine-readable output |
| `syntact packs` | List the registered packs: name, language id, extensions |
| `syntact trace <PACK> <FILE>` | Per-region recovery events (offset, kind, repair ops, resync point) for every registered pack — repair ops for the JSON pack's LR planner, native recovery regions for the other packs; `--json` for machine-readable output |
| `syntact lsp` | The `.gir` grammar language server over stdio |
| `syntact pack-lsp` | The pack language server over stdio for the ten pack languages |
| `syntact pgo <FILES…> [--pack <PACK>] --out <DIR>` | Emit the PGO pipeline for a pack (roadmap §6.1 pass 13): a deterministic instrument → train → merge → use → bench artifact set over the profile corpus; `--json` for machine-readable output |
| `syntact bench <FILES…> [--pack <PACK>] [--iters N]` | The §9.1 budget report: per-document full-parse and tree-build medians judged against the §10.1 budget rows (release-gated; debug builds report rows unjudged); `--save-baseline <DIR>` writes the §10.2 report artifact, `--baseline <FILE>` prints deltas against one; `--json` for machine-readable output |
| `syntact fuzz <FILES…> [--pack <PACK>] [--cases N] [--seed S]` | The §9.1 fuzz harness: the §11.1.5 invariants (safety, lexer determinism, incremental equivalence, losslessness, recovery determinism, query determinism) over mutated seed documents — deterministic (fixed-seed xorshift, std-only, no nightly tooling); violations exit FAIL with seed/case provenance; `--json` for machine-readable output |
| `syntact import <GRAMMAR.js> [-o <FILE>]` | Convert a tree-sitter `grammar.js` into gir-surface KDL through the importer (issue 037), gated to load back through the loader, with the mapped/dropped/why conversion report; `--json` for machine-readable output |
| `syntact test-all <GRAMMAR.gir> <FILES…>` | The cross-backend differential oracle (roadmap §7.4): descent vs the table-driven LR(1) driver over the corpus — the backends must agree on every document; rejected runs report the table error state, offset, and expected-token set; with no FILE arguments a §5.2 package's declared `corpus/` cases are the run (§5.2's *"corpus/ — conformance cases (+ expectations)"* — each case's `tolerated N` budget enforced, a case exceeding it a negative verdict); `--json` for machine-readable output |
| `syntact playground [--host H] [--port P] [--max-request N]` | The local playground web UI (roadmap §9.1 row 10, §9.3, issue 038): bind a loopback listener, print the ready banner, and serve the playground — `GET /` renders the self-contained page (inline CSS and JS, no build step; source, tokens, tree, status, query-matcher, and bench panes over the wire protocol), backed by the registry-backed parse service — `GET /packs`, `POST /parse {pack, source}`, `POST /query {pack, source, query}` (the §9.3 query-matcher pane: the query compiles against the pack's own kind space and the matches come back with named captures and source slices), `POST /bench {pack, source}` (the §9.3 bench-button pane: the median full-parse and tree-build costs over the pasted source, the losslessness gate marked), `POST /lex {pack, source}` (the §9.3 lexer-mode-stack pane: the pack's own lex-mode facet runs its declared modes over the lexgen mode lexer and the deterministic `(mode, depth)` timeline comes back; packs without a mode model refuse by name), `POST /trace {pack, source}` (the §9.3 parse-state trace overlay: the pack's registered shadow automaton — the harness trace fixture — drives the §7.4 table machine and the positional decision trace comes back, the expected set named on rejection; packs without a registered automaton refuse by name), and the §9.3 shareable permalinks — `POST /permalink {pack, source}` mints `/p/<segment>` (the state encoded into the path, no storage) and `GET /p/<segment>` serves the page that bootstraps from `GET /permalink/<segment>` — for all ten packs until stopped; `--json` switches the banner to machine-readable output |

Both servers accept `--max-message` to bound one framed inbound message (default 8 MiB). For editor
wiring, raw session transcripts, and what each server answers, see the book chapters on the
[grammar LSP](docs/book/grammar-lsp.md) and the [pack LSP](docs/book/pack-lsp.md).

### Language packs

One crate per language, named `packs-<language>`, each shipping a lossless parser on the event protocol:

- **JSON** (`packs-json`) — the reference pack and the differential oracle; the hand-written parser
  precedes codegen so generation chases a known-good shape.
- **Flagship packs** — `packs-toml`, `packs-typescript`, `packs-python`, `packs-rust`, `packs-c`, `packs-sql`.
- **Community packs** — `packs-ini`, `packs-csv`, `packs-markdown`.

Every pack exposes `parse(source) -> Arc<GreenNode>` plus dense `kinds`/`token_kinds` tables that the
query compiler resolves against. One canonical registration of the ten packs lives in
[`crates/pack-registry`](crates/pack-registry) — name, language id, and extension lookups plus the
uniform entry points — consumed by the CLI, both language servers, and the playground server. For
the full walkthrough — event protocol, incremental reparsing,
queries, recovery — read [the book](docs/book/SUMMARY.md).

## Status

> [!NOTE]
> The workspace is versioned 1.1.0 with the public API frozen: `docs/api-snapshot.md` is pinned by
> `crates/cli/tests/api_snapshot.rs`, so any added, removed, or retyped `pub` item fails the test suite
> until the snapshot is consciously regenerated. The crates are not published on crates.io yet — use the
> git dependencies shown in the Quickstart. The workspace builds on Rust 1.85+ (edition 2024); CI runs
> rustfmt, clippy with `-D warnings`, the full test suite, and rustdoc with warnings denied on
> `ubuntu-latest` with stable Rust, and a release workflow cuts a git-cliff changelog on `v*` tags.

## Learn more

- [The syntact book](docs/book/SUMMARY.md) — fourteen chapters: getting started, the event protocol, the
  pack walkthrough, incremental reparsing, queries, the downstream query layer, recovery, codegen, token
  classes, the PGO pipeline, the cross-backend oracle, the tree-sitter import wedge, and the two language
  servers.
- [Architecture and roadmap](docs/architecture-and-roadmap.md) — the full design with primary-source
  evidence pointers (oxc, tree-sitter, rust-analyzer, rowan, grmtools, lezer) and architecture decision records.
- [Cookbook recipes](docs/cookbook/recipes/) — tested, executable examples: parsing, the event stream,
  incremental reparse, rope input, queries, recovery planning, the generated parser, the PGO pipeline,
  the cross-backend oracle, token classes, and the tree-sitter import.
- [Semver policy](docs/semver-policy.md) and [API snapshot](docs/api-snapshot.md) — what the 1.0 promise
  covers and the frozen inventory that enforces it.
- [`crates/cli/src/lib.rs`](crates/cli/src/lib.rs) — the CLI is a pure function from arguments to exit
  codes, so integration tests drive the same entry point you do.
- [Contributing](CONTRIBUTING.md) and [Security policy](SECURITY.md) — the gates a change must pass,
  the frozen-API and diff-stability conventions, and how to report vulnerabilities; the license
  texts live in [LICENSE-MIT](LICENSE-MIT) and [LICENSE-APACHE](LICENSE-APACHE).
