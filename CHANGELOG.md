# Changelog

All notable changes to syntact are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/); versions follow
the [semver policy](docs/semver-policy.md).

## [Unreleased]

### The §5.2 package `corpus/` — the package declares its conformance corpus

- **gir-syntax + cli + bench + readme + book**: the roadmap §5.2 anatomy's *"corpus/ —
  conformance cases (+ expectations)"* — grep-verified missing (`corpus` appeared nowhere
  under `crates/gir-syntax/`; `cmd_testall` refused with *"no corpus documents given"*
  whenever FILE arguments were empty, and the harness's issue-017 corpus format had no
  package-side surface). The seam mirrors the queries half: `PackageDoc.corpus` discovers
  the package's `corpus/` directory — every regular file, sorted by file name for
  determinism, the text riding verbatim (the format is the consumer's, the loader is
  discovery only). The CLI consumes it at the two corpus-shaped commands: `test-all`
  over a §5.2 package with no FILE arguments runs the declared cases through the §7.4
  oracle, each case's `tolerated N` line riding along as its budget — the report's new
  `budget_exceeded` verdict (a case whose descent error count exceeds its budget is a
  negative verdict independent of backend agreement; the exit rule is
  disagreements == 0 ∧ budgets met ∧ deterministic) — and `conflicts`' §6.2 ambiguity
  heatmap profiles the same cases when no documents are given. Explicit FILE arguments
  win over the declared corpus; a corpus file that does not parse refuses by file name
  (content-shaped, exit 1); a package without `corpus/` and no documents stays the
  usage refusal; the package identity line reports the corpus count.
  Gates: `crates/gir-syntax/tests/package_corpus.rs` (the sorted discovery, the verbatim
  text, the missing-directory empty list, the nested-dir skip, the layering parity —
  layout/queries/IR unchanged by the corpus's presence), `crates/cli/tests/package.rs`
  (test-all over the declared corpus, the budget refusal and the within-budget pass,
  the off-format refusal by file name, the no-corpus usage error, the conflicts heatmap
  over the corpus, explicit documents winning), the existing `testall.rs` suite and
  benches unchanged; criterion suite `crates/bench/benches/package_corpus.rs`
  (`cargo bench -p bench --bench package_corpus`: `package/corpus_load` beside
  `package/load` and the `package/corpus_parse` format parse); consumer example
  `crates/cli/examples/package_corpus.rs` (`cargo run -p cli --example package_corpus`).
  API snapshot regenerated consciously (the 1.x backward-compatible additions:
  `package::PackageCorpus` + the `PackageDoc.corpus` field + the test-all
  `tolerated`/`budget_exceeded` rows).

### The §5.2 package layout — the multi-file `.gir` package directory loads

- **gir-syntax + cli + bench + readme**: the roadmap §5.2 *"Package layout (v2)"* block —
  grep-verified missing (`read_dir`/`is_dir` appeared nowhere under `crates/`; the loader
  walked one `KdlDocument` per load, and `manifest.kdl` existed only as the PGO pipeline's
  unrelated emitted artifact). The seam: `gir_syntax::load_package(dir)` reads the §5.2
  file set in the roadmap's listing order — `manifest.kdl` + `grammar.kdl` required, the
  optional `tokens.kdl`/`scanner.kdl`/`recovery.kdl`/`incremental.kdl`/`indexing.kdl`
  merged as their top-level nodes — into one merged surface document loaded by the exact
  single-document walk, so a package and its equivalent single file lower to the same IR
  by construction (the parity oracle the package suite pins). The package layer adds what
  one file cannot carry: the manifest's identity enforced against the `language` node
  (`name` must agree; an absent language version adopts the manifest's), the manifest's
  `dialects` extending the language node's declared set manifest-first (§5.4 row 6's
  mapping), `opt-level` validated against §7.10's tier names with §9.1's *"O1 default"*,
  `capabilities` recorded free-form, per-file section discipline (a known section in a
  file §5.2 does not assign it to is a `MisplacedSection` warning — the forward-compat
  posture of §5.1 principle 5), and one provenance row per loaded file
  (`PackageDoc.layout`). Files outside §5.2's anatomy are not package surface: the loader
  reads exactly the seven roadmap files. The CLI's grammar commands share one input seam
  (`load_grammar_input`): a directory is a package, a file the single document — `check`,
  `build`, `conflicts`, and `test-all` (the oracle re-parses the package's canonical
  merged document) all take the directory; the manifest identity line prints, the exit
  codes keep their classes (missing `manifest.kdl` is IO-shaped exit 2, content refusals
  stay exit 1), and the emitted crate path (`build -o`) works unchanged over the package
  grammar.
  Gates: `crates/gir-syntax/tests/package.rs` (the parity oracle, the identity/manifest
  refusals, the dialect union, the tier validation, the misplacement warning, the
  forward-compat sections, the minimal package, the not-a-directory refusal),
  `crates/cli/tests/package.rs` (the four commands over a package directory, the
  missing-manifest usage refusal, the identity-mismatch verdict, the emitted crate), the
  existing `cli.rs`/`surface.rs`/`section_warnings.rs` suites unchanged; criterion suite
  `crates/bench/benches/package_load.rs` (`cargo bench -p bench --bench package_load`:
  `package/load` beside the equivalent `document/load`); consumer example
  `crates/cli/examples/package_load.rs` (`cargo run -p cli --example package_load`).
  API snapshot regenerated consciously (the 1.x backward-compatible additions:
  `package::{FileRole, OptLevel, Manifest, LayoutFile, PackageWarning, PackageDoc,
  PackageQuery, PackageError, load_package, load_package_grammar, PackageKinds}` + the
  `GirDoc`-shaped field rows).

### §7.8's build-time query validation — the package's `queries/*.scm-q` refuses at build time

- **gir-syntax + cli + bench**: the roadmap §7.8 build-time bullet — *"every pattern in
  `queries/*.scm-q` is validated against the grammar (unknown node kinds/fields are build
  errors — DX win over tree-sitter where query typos surface at runtime)"* — had no
  package-side half (no `.scm-q` file was read anywhere; the query compiler validated
  only against a host-supplied resolver, the playground's POST /query). The seam data
  lives where the grammar lives: `PackageDoc.queries` (the `queries/*.scm-q` discovery,
  sorted by file name for determinism) and `PackageDoc.kind_resolver()` — the package's
  node-kind name space in query spelling, following the shipped packs' `KIND_NAMES`
  convention exactly (tree-visible rules first in surface order, then tree-visible
  tokens, ids strictly ascending; non-node rules and tokens stay unresolvable — the
  documented subset matches nodes, the `_` wildcard covers token children). The CLI's
  grammar-input seam compiles every pattern at load time through the query compiler's
  existing `compile(text, resolver)` contract — a typo'd kind is a negative verdict
  naming the file and the byte (`queries/typo.scm-q: unknown kind \`objct\` at byte 1`),
  so the §7.8 error surfaces at `check`/`build` time, before any parser runs. Fields are
  not part of the documented query subset v0 (no field syntax exists to validate); the
  parenthetical's kinds half is the complete validation surface the language can express.
  Gates: `crates/gir-syntax/tests/package_queries.rs` (the `KIND_NAMES`-convention name
  space, the sorted discovery, the compile-through, the span-carrying typo refusal),
  `crates/cli/tests/package.rs::package_queries_validate_at_build_time` (the good pattern
  rides check/build; the typo refuses both at exit 1); criterion suite
  `crates/bench/benches/package_queries.rs` (`cargo bench -p bench --bench
  package_queries`: `package/kind_names`, `package/query_compile`); consumer example
  `crates/cli/examples/package_queries.rs` (`cargo run -p cli --example
  package_queries`).

### The playground's parse-state trace overlay — §9.3's pane list closes its last named gap

- **lr-shadow + harness + pack-registry + playground-server + readme**: the pane list's
  *"parse-state trace overlay"* — the last entry of the pair the bench-pane changelog
  entry named still-open ("the parse-state trace overlay and the lexer mode stack — each
  waits on the per-pack automaton / lex-mode data the registry does not carry") — closes
  end to end, and the pane list is now filled: [`driver::parse_timeline`] +
  [`StateTimeline`] (the §7.4 table machine's positional recorder — one `(state, feed
  cursor)` row per decision, deterministic and per-run, the rejection's own decision
  included; `parse`/`parse_traced` keep their allocation-free paths — the timeline rides
  an optional recorder, never a second machine loop); the harness trace fixture
  (`harness::trace` — the calibration fixture's JSON shape plus a whitespace trivia
  token, so pretty-printed documents trace too) compiling its `lexgen` scanner and its
  LR(1) shadow automaton once behind `OnceLock`s, driving the machine, and mapping the
  decision rows back to the consulted byte ranges with the §7.4 expected-set extraction
  on rejection (stranger bytes feed as the oracle's stranger terminal and reject with
  the expected set — total, never a hang); the registry's opt-in automaton facet
  (`PackEntry.automaton` + `with_automaton`, structural tuple rows, the json entry
  wired through `harness::trace` — the fixture automaton's new home beside its
  calibration sibling); `POST /trace {pack, source}` over the shared guards, a pack
  without a registered automaton refusing by name (nine of ten today — never a silently
  empty trace); and the page's parse-states pane + trace button. The §9.3 pane list is
  filled: source, tokens, CST, recovery status, trace overlay, mode stack, recovery
  visualization (the status pane's ERROR verdict, the slice notes' scoping), query
  matcher, bench button — every pane has its feeder.
  Gates: `crates/lr-shadow` driver tests (the timeline suites: order, determinism,
  per-run isolation, the stopping decision), `crates/harness/tests/trace.rs` (the
  fixture contract: compact + pretty sources, rejection offset/expected, stranger
  bytes, empty feed), `crates/pack-registry/src/tests.rs`, `crates/playground-server/
  tests/trace.rs` (the wire contract), the ui suite's trace-pane markers; criterion
  suite `crates/bench/benches/playground_trace.rs` (`cargo bench -p bench --bench
  playground_trace`); consumer example `crates/cli/examples/parse_state_trace.rs`
  (`cargo run -p cli --example parse_state_trace`). API snapshot regenerated
  consciously (`StateTimeline`, `parse_timeline`, `TOKEN_NAMES`, `trace`,
  `TraceRow`/`TraceRejection`/`ParseStateTraceFn`/`AutomatonFacet`,
  `PackEntry.automaton`, `with_automaton`, `render_trace`).

### The playground's lexer-mode-stack pane — §9.3's pane list closes its mode half

- **lexgen + packs-csv + pack-registry + playground-server + readme**: the pane list's
  *"lexer mode stack"* — the mode-stack half of the pair the bench-pane entry named
  still-open ("the parse-state trace overlay and the lexer mode stack — each waits on the
  per-pack automaton / lex-mode data the registry does not carry … no pack runs the lexgen
  mode lexer yet") — closes end to end, and the repo's first pack runs the lexgen mode
  lexer (issue 022): [`ModeLexer::scan_traced`] (one engine, two outputs — `scan`'s
  lexemes exactly, plus the maximal `(mode, depth)` stack-state runs that partition
  `[0, len)`; a stack-moving token belongs to the state it left, so spans never split a
  lexeme); the CSV pack's declared `csv`/`quoted` mode table (`packs_csv::modes` — `"`
  pushes, `""` stays, the closing `"` pops, RFC 4180 line-spanning quotes included) with
  [`mode_spans`] as the facet fn, gated differentially against the reference parse: the
  pushed runs equal the `QUOTED` ranges' `[start+1, end)` mirrors byte for byte across
  the corpus (one contract, two engines — the facet is a view, the reference parse stays
  the conformance surface); the registry's opt-in lex-mode facet (`PackEntry.lex_modes`
  + `with_lex_modes`, the `kind_names` posture — structural tuple rows, so a pack never
  depends on the registry); `POST /lex {pack, source}` over the shared guards, a pack
  without a mode model refusing by name (never an empty stack rendered as data); and the
  page's lexer-modes pane + modes button. Still open from the pane list: the parse-state
  trace overlay — it waits on the shadow-automaton trace, next.
  Gates: `crates/lexgen/tests/modes.rs` (the timeline suites: partitions, nesting,
  scan-trace agreement), `packs/csv/src/tests.rs` (the differential gate against the
  reference `QUOTED` ranges), `crates/pack-registry/src/tests.rs` (the facet contract),
  `crates/playground-server/tests/lex.rs` (the wire contract), the ui suite's mode-pane
  markers; criterion suite `crates/bench/benches/playground_lex.rs` (`cargo bench -p
  bench --bench playground_lex`: the quoted-CSV round trip, the no-facet refusal, the
  wire serialization); consumer example `crates/cli/examples/lex_modes.rs` (`cargo run
  -p cli --example lex_modes`). API snapshot regenerated consciously (`ModeSpan`,
  `ModeTrace`, `scan_traced`, `LexModeSpanRow`/`LexModeSpansFn`/`LexModeFacet`,
  `PackEntry.lex_modes`, `with_lex_modes`, `render_lex`).

### The playground's shareable permalinks — §9.3's "shareable permalinks", with the state in the path

- **playground-server** + **readme**: the pane work's named gap closes — §9.3 says the web UI is
  *"Local-first web UI … with shareable permalinks"*, and grep-verified the service never had
  any (no permalink anywhere in the tree; the router is stateless with "no query string support").
  The design follows from the statelessness instead of fighting it: the link **is** the state.
  `POST /permalink {pack, source}` mints `/p/<segment>` — the versioned payload
  `[version][pack_len u16 LE][pack][source]`, unpadded base64url (URL path-safe: no `/`, `?`,
  `&`, `=`), deterministic so the same state always mints the same bytes — and the wire never
  re-implemented client-side: the page's share button installs the returned path with
  `history.pushState`, and a link opened at `GET /p/<segment>` serves the same self-contained page,
  whose bootstrap fetches `GET /permalink/<segment>` and re-parses (the pack option is checked
  against the roster after restore — an unknown pack names the refusal, never a silent no-op).
  Refusals keep the service's discipline end to end: minting through the shared 413/400/404 guards
  (a permalink to an unregistered pack is broken by construction), a broken segment is a **named**
  refusal — `malformed permalink: invalid base64url / truncated payload / unsupported version /
  pack length out of range / payload is not utf-8` — never a best-effort decode into garbage, and
  the restore route refuses an unregistered pack exactly like `/parse`. UTF-8 round-trips (the
  payload is bytes, the source never re-quoted through a lossy path). Gates:
  `playground-server/tests/permalink.rs` (the mint/restore round trip with the page-identical
  `GET /p/<segment>`, byte-determinism, UTF-8/empty/newline sources, the five malformed-segment
  refusals with their causes, the unregistered-pack refusals on both mint and restore, the
  405/404/413/400 guards — the hand-decoded base64url vectors documented in the suite), the ui
  suite's share-button and bootstrap markers; criterion suite
  `crates/bench/benches/playground_permalink.rs` (`cargo bench -p bench --bench
  playground_permalink`: the mint and restore round trips beside the codec round trip); consumer
  example `crates/cli/examples/playground_permalink.rs` (`cargo run -p cli --example
  playground_permalink` — mint, determinism check, restore, both refusals, through the pure
  router). API snapshot regenerated consciously (`encode_permalink`, `decode_permalink`,
  `PermalinkError`, `render_permalink`, `render_link_target`).

### The playground's bench button — §9.3's pane list closes its wireable slice

- **playground-server** + **readme**: the pane list's *"bench button"* — the pane the web UI's doc
  comment listed as unfillable ("a pane the wire still cannot fill … appears when the service
  grows the endpoint that feeds it") — is the last pane whose feeder needs nothing the tree does
  not already ship: `POST /bench {pack, source}` measures the pack's own reference parse over the
  pasted source through the registry seam. The measurement mirrors the CLI bench report's proven
  shape (`crates/cli/src/bench.rs`, §10.1's two registry-measurable rows): one untimed parse for
  the document facts (recovery verdict, token/node counts, the §3.3 losslessness gate — a bench on
  a non-lossless parse is a failure, so the gate rides every report), the median full-parse cost
  per byte over 64 timed runs, and the median `process → drive_sink → finish` tree-build cost per
  node over the pack's own event stream (the stream wrapped in the synthetic root outside the
  timed region — the row measures the build, not event construction). Scope note, stated in the
  route's rustdoc: the §10.1 budget *verdicts* stay with `syntact bench` (§9.1 row 4) — the pane
  reports measurements, not pass/fail gates. The response is deterministic JSON in shape (fixed
  field order; the medians vary by host, so the suite pins the deterministic fields exactly and
  the medians' sanity bounds, never values — the honest version of the wire's same-request-same-
  bytes contract for a timing route). The page grows the pane: the bench button beside parse, the
  report rows (bytes/tokens/nodes/verdict, parse ns/B with the run count, tree-build ns/node or
  n/a for a null row, the losslessness mark). Still open from the pane list: the parse-state trace
  overlay and the lexer mode stack — each waits on the per-pack automaton / lex-mode data the
  registry does not carry (the only pack automaton is the JSON fixture in `harness::metrics`;
  no pack runs the lexgen mode lexer yet), so this is the slice that could close end to end.
  Gates: `playground-server/tests/bench.rs` (the measured report with exact token/node pins for
  the fixture, the field-order contract across runs, the median sanity bounds, every registered
  pack lossless, the 405/404/413/400 guards), the ui suite's bench-pane markers; criterion suite
  `crates/bench/benches/playground_bench.rs` (`cargo bench -p bench --bench playground_bench`);
  consumer example `crates/cli/examples/playground_bench.rs` (`cargo run -p cli --example
  playground_bench`). API snapshot regenerated consciously (`BENCH_ITERS`, `wire::BenchReport`,
  `wire::render_bench`).

### The playground query matcher — §9.3's pane-list "query matcher", over the endpoint that feeds it

- **pack-registry** + **playground-server** + **query** + **bench** + **readme**: the roadmap's
  pane list (§9.3) — *"Panes: source, tokens, CST (with trivia/error nodes), parse-state trace
  overlay, lexer mode stack, recovery visualization (repairs shown as diffs), query matcher, bench
  button"* — grew its second slice. The web UI's first slice deliberately left the query matcher
  unstubbed ("a pane the wire cannot fill … appears when the service grows the endpoint that feeds
  it"); of the four panes still pending, the query matcher is the only one whose feeder needs
  nothing the tree does not already ship — the trace overlay and mode stack need per-pack automaton
  and lex-mode data the registry does not carry, the bench button needs a benchmark endpoint — so
  this is the slice that could close end to end. The seam is two-sided. **pack-registry**: the
  one-canonical-registration convention applied to kind names — every pack's `kinds` module now
  exports `KIND_NAMES` (the node-kind names in query spelling, lowercase kebab, id order) and
  `PackEntry` carries it (`kind_names`), so a query compiles against *the pack's own kind space*
  instead of each consumer's hand-rolled `JsonKinds` fixture (grep-verified: every existing
  `KindResolver` impl duplicated its pack's names — the query fixtures, the benches, the fuzz
  probe). **playground-server**: `POST /query {pack, source, query}` — the body extractor grows
  the third field, the query compiles through the registry facet (unknown kinds refuse with the
  span, §7.8's *"unknown node kinds … are build errors"* discipline), a foreign predicate
  (`Custom`) refuses by name before any matching runs (`unsupported predicate: #x? — the service
  implements the eq?/not-eq? built-ins` — the never-silently-skip convention; the pull cursor's
  predicate closure can only drop matches, so a half-served filter would lie), the pack's event
  stream packs into the §7.8 `Output` and one `QueryCursor` pass produces the match list, and
  `render_query` serializes it deterministic-JSON (fixed field order, named captures via the
  compiled query's new `capture_names` slot table — **query**: `CompiledQuery` now retains the
  `@name`→slot mapping it previously discarded, so match reports carry names, not slots; tree-
  sitter's capture shape). `GET /query` is a 405, unknown packs 404 with the roster message, bad
  bodies 400/413 — the service's routing discipline. The page grows the pane: a query input, the
  match list with per-capture source slices, and the named-refusal display; self-containment
  holds (inline CSS and JS, no external assets, the grid collapses on a phone viewport).
  Gates: `playground-server/tests/query.rs` (the named-capture round trip byte-for-byte
  deterministic, captureless and child patterns, unknown kind/predicate/pack refusals with their
  spans, the routing guards), `pack-registry/tests/kind_names.rs` (every registered pack exposes
  its names — ascending ids, unique names, the anchor set across all ten packs), the ui suite's
  pane markers; criterion suite `crates/bench/benches/playground_query.rs` (`cargo bench -p bench
  --bench playground_query`: the pair probe beside the wildcard probe — every node matches — and
  the wire serialization); consumer example `crates/cli/examples/playground_query.rs`
  (`cargo run -p cli --example playground_query` — the endpoint driven through the pure router,
  refusals included). API snapshot regenerated consciously (`PackEntry::kind_names`,
  `CompiledQuery::capture_names`, `render_query`, `extract_pack_source_query`). Still open from
  the pane list: the parse-state trace overlay, the lexer mode stack, and the bench button — each
  waits on the registry facet its wire needs.

### The grammar LSP's warning squiggles — §5.1's forward-compat findings reach the editor

- **lsp**: the section-warnings change's named follow-up — *"(warning-squiggles are a
  follow-up)"* — closed. The loader records `SurfaceWarning::UnknownSection { name, span }` on
  the document (§5.1 principle 5's *"unknown sections are warnings"* half) and the CLI prints
  each one on stderr, but the grammar LSP's document model loaded through the warning-blind
  entry, so an editor showed a forward-compat package (a `.gir` authored against a newer schema
  revision, §5.2's `recovery`/`scanner`/`incremental` sections) as perfectly clean while the
  same file's `syntact check` printed the warning — the tooling disagreed with the compiler
  about the same document. `Document::reanalyze` now maps every load warning to an LSP
  diagnostic at the skipped section's own span, severity 2 (Warning), message shaped like the
  CLI's (`unknown section \`recovery\` at byte N — skipped (§5.1 forward-compat)`) — errors
  keep severity 1 (the annotation gate's half of the same sentence stays a refusal, never
  downgraded). Bench: `document_open_forward_compat` group in `crates/bench/benches/lsp.rs`
  (the warning-carrying open beside the clean one). Gate: `crates/lsp/tests/warning_squiggles.rs`
  (the forward-compat section squiggles once at its span, clean documents warn nothing, the
  typo'd-annotation refusal keeps its error severity).

### The reuse boundary — §5.4 row 3's `@reuse` end to end

- **descent** + **descent-lower** + **codegen-rust** + **incremental**
  + **lsp**: the *"`@reuse`, `@fragile`, `margin`, `context_key` |
  incremental compiler | statement/block-level reuse, 25-char margin"*
  row's remaining datum. The surface half shipped with issue 030
  (`reuse="true"` lowers into `gir_ir::Rule::reuse`, "worth reusing
  incrementally") and the render round-trip re-emits it — but no
  descriptor carried the flag and nothing consumed it (grep-verified:
  no `reuse` in `descent-lower`, `codegen-rust`, or `incremental`
  before this change; the CHANGELOG's fragile and margin entries
  called the row's first datum "shipped with the surface" while its
  consumer pass — §6.1 pass 9's *"Reuse-boundary inference — choose
  node kinds worth parse_state-stamping"*, §7.4's *"is_reuse_boundary:
  bool — valid entry state for subtree reuse"*, §5.3's *"reuse =
  [object, array] // value is cheap; objects/arrays are worth
  reusing"* — had no implementation). Now the flag rides the
  descriptors (`RuleDesc::reuse`, beside `fragile`), the emitted crate
  exports the annotated kinds in `REUSE_RULE_KINDS` (the
  `FRAGILE_RULE_KINDS` discipline inverted: the fragile table lists
  the regions that must not reuse, this one lists the regions worth
  reusing), and the reuse engine's region seam consumes the
  selection: `Engine::incremental_edit_with_region_boundary` takes the
  host's resolved boundary bit and refuses the reuse credit for a
  region rooted outside the declared boundaries
  (`Rejection::UndeclaredReuseBoundary`, hit/reuse counters zeroed,
  stream still fresh-lex-identical — the issue 030 equivalence gate;
  an existing `RegionSwitch` refusal stands, the fragile gate's
  discipline). The refusal is a selection, not a soundness verdict:
  §5.3's "value is cheap" half — the caller reparses the region fresh
  instead of keying subtree-reuse bookkeeping on it. `true` is inert
  (byte for byte the plain region edit), so an unannotated grammar's
  host — every region a boundary, the §5.4 default-inference column's
  statement/block-level reuse — keeps today's behavior exactly.
  Behavioral gate: the same region edit grants the credit on a
  declared boundary root (fast path hits, tokens reused) and refuses
  it on an undeclared root with an unchanged stream
  (`incremental/tests/reuse_boundary.rs`,
  `descent-lower/tests/reuse_carrier.rs`,
  `codegen-rust/tests/reuse_emission.rs`). Consumer example
  `crates/cli/examples/reuse_boundary.rs`
  (`cargo run -p cli --example reuse_boundary` — the annotation →
  descriptor → gate wiring); criterion suite
  `crates/bench/benches/reuse_boundary.rs` (declared pass-through
  beside the refused undeclared root). The grammar LSP's hover row for
  `reuse` now states the real contract (the boundary selection and
  the emitted export) instead of the stamping claim nothing
  implemented, and the API snapshot is regenerated for the descriptor
  field, engine method, rejection variant, and emitted export.

### The playground web UI — §9.3's local-first page over the parse service

- **playground-server** + **bench** + **readme**: the roadmap's
  *"Local-first web UI … The playground is also the project's
  marketing surface"* (§9.3), first slice — grep-verified absent
  before this change (issue 038 scoped the playground to the HTTP
  parse service; `route` served only `GET /packs` and `POST /parse`,
  `serialize_response` hardcoded `Content-Type: application/json`,
  `GET /` was a 404, and the README's "web UI" row was aspiration —
  no `text/html` anywhere in the crate). `GET /` now serves the
  self-contained page (`ui::PAGE`): inline CSS and JS, no build step,
  no external assets, responsive (grid collapses to one column on a
  phone viewport), and the §9.3 pane set's first slice — source,
  tokens, the CST with ERROR-node marks, and the recovery status —
  over exactly the wire protocol the service already speaks (the
  roster fills the pack picker from `GET /packs`; `POST /parse` fills
  the panes; a pane the wire cannot fill — parse-state trace overlay,
  lexer mode stack, query matcher, bench button — is not stubbed; it
  appears when the service grows the endpoint that feeds it).
  `Response` gains the `content_type` field it always needed
  (`application/json` for the JSON routes, `text/html; charset=utf-8`
  for the page) and `serialize_response` emits it — the wire was
  previously wrong-by-omission for any non-JSON body. API snapshot
  regenerated consciously (`ui` module, `PAGE`, the two content-type
  consts, `Response::content_type`). Gates:
  `crates/playground-server/tests/ui.rs` (200 + content type + `<!DOCTYPE
  html>`, the pane markers, the page consumes `/packs` and `/parse` and
  marks `error` nodes, self-containment — no `<script src=`, no
  `<link`, no `https://`, inline `<style>`/`<script>` — JSON routes
  keep their content type, wire carries the page content type, the
  page serves over a real socket), criterion suite
  `crates/bench/benches/playground_ui.rs` (`cargo bench -p bench
  --bench playground_ui`: the page arm beside its serialization and
  the JSON hand-off), README playground row updated to describe the
  served page.

### The forward-compat section contract — §5.1 principle 5's "unknown sections are warnings" half

- **gir-syntax** + **cli** + **importer** + **lsp**: the roadmap's
  *"Versioned + feature-gated. … unknown annotations are errors,
  unknown sections are warnings (forward-compat)"* principle, section
  half — issue 004's loader refused every top-level node outside
  `language`/`tokens`/`grammar` (`SurfaceError::UnknownSection`), the
  opposite of the contract: a package authored against a newer schema
  revision — §5.2's `manifest`/`scanner`/`recovery`/`incremental`/
  `indexing`/`queries` sections, consumed by a later compiler — could
  not load at all. The refusal becomes the warning it was specced as:
  a new `SurfaceWarning` enum records `UnknownSection { name, span }`
  on the document (`GirDoc::warnings`, document order), the walk skips
  the node wholesale — no annotation gate runs inside a section the
  loader does not model (a typo'd key on a *known* section still
  refuses, the annotation gate's half of the same sentence) — and the
  load succeeds. `load_grammar_with_warnings` surfaces the records
  beside the grammar; `syntact check`/`build`/`conflicts` print each
  one on stderr (`warning: unknown section \`recovery\` at byte 92 —
  skipped (§5.1 forward-compat)`) with the verdict/exit code
  unchanged — the compiler never silently skips a section it does not
  model, and stdout's verdict stays the machine-readable stream. The
  grammar LSP's `error_span` mapping drops the removed variant
  (warning-squiggles are a follow-up). API snapshot regenerated
  consciously: `SurfaceWarning`, `GirDoc::warnings`, and
  `load_grammar_with_warnings` in; `SurfaceError::UnknownSection`
  out. Gates: `gir-syntax/tests/section_warnings.rs` (the §5.2 section
  names each recorded-and-skipped with span slices, message shape,
  clean documents carry none, the annotation boundary still refuses on
  known sections, both entry points, the round-trip drops skipped
  sections), `check_loads_a_forward_compat_package` in
  `crates/cli/tests/cli.rs`, consumer example
  `crates/cli/examples/section_warning.rs`
  (`cargo run -p cli --example section_warning`), criterion suite
  `crates/bench/benches/section_warning.rs` (`cargo bench -p bench
  --bench section_warning`: the clean load beside the six-section
  forward-compat load).

### The determinism-score artifact — §6.2's first-class CLI report

- **cli**: micro-debt — `syntact build` and `syntact conflicts` no
  longer exit 1 **silently** on a grammar the loader refuses: both
  commands swallowed the spanned `SurfaceError` (`let Ok(grammar) =
  load_grammar(&text) else { return FAIL; }`) and printed nothing, so
  `conflicts /tmp/broken.gir` failed with an empty stream — the repo's
  named-refusal convention ("the compiler never silently skips work")
  applied to the CLI's own error paths. Both refusals now print the
  error (and `build`'s lexer stage names itself: `lexer refused: …`,
  the same wording `conflicts`' corpus profile already used).

- **gir-analysis** + **cli**: the roadmap §6.2 output-artifacts block's
  first line — *"determinism score: 98.7% of productions deterministic
  (LL(1): 91.2%, k>1: 7.5%)"* — was the one artifact of the block that
  never shipped: the report classified per rule since issue 012
  (`rule <n> backend=… ll1=…` lines, conflict sites, §6.2 ambiguity
  marks with their two derivations, and the corpus heatmap) but never
  aggregated the verdicts, and grep-verified absent (`score`/`percent`/
  `determinism score` in `crates/gir-analysis/src/` and the CLI: only
  doc-comment prose). `gir_analysis::DeterminismScore` folds the
  verdicts into the headline number with an honest mapping onto the
  codebase's classification: the denominator is the reachable
  productions (unreachable rules never ship in a parser); the
  deterministic set is the descent + pratt backends — one-token
  dispatch, or dispatch the pratt tables resolve (the §6.2
  k>1/checkpoint-deterministic analogue); table fallback and
  GLR-island candidates stay OUT of the deterministic set (the score
  reports determinism, not build viability —
  `DeterminismReport::all_deterministic` already answers that with the
  island-accepted semantics). Shares are percents of the productions,
  so score = LL(1) share + k>1 share, one decimal each, rendered as
  the §6.2 line verbatim. The line closes the report's Display
  (snapshot updated consciously in
  `crates/gir-analysis/tests/analysis.rs`), so `syntact conflicts`
  prints it with every report; `syntact check <GRAMMAR.gir>` now
  computes the analysis after a clean load and prints the score
  (plus a count line when LL(1) conflict sites exist) — the §9.1 check
  row's *"full analysis: conflicts, determinism score"* half, exit
  semantics unchanged (the load verdict stays the exit code; conflicts
  is the negative-verdict command). API snapshot regenerated for
  `DeterminismScore` (+ its fields and percent accessors) and
  `DeterminismReport::score`. Gates:
  `gir-analysis/tests/analysis_score.rs` (full LL(1) score, table
  fallback dropping it, pratt rules landing in the k>1 bucket,
  unreachable productions out of the denominator, the line as the
  Display's last row), consumer example
  `crates/cli/examples/determinism_score.rs`
  (`cargo run -p cli --example determinism_score`), criterion suite
  `crates/bench/benches/determinism_score.rs` (`cargo bench -p bench
  --bench determinism_score`: the JSON-grammar computation beside the
  aggregate and the automaton-ride over the conflicting fixture).

### The unknown-annotation gate — §5.1 principle 5's "unknown annotations are errors" half

- **gir-syntax** + **lsp**: the roadmap's *"Versioned + feature-
  gated. … unknown annotations are errors, unknown sections are
  warnings (forward-compat)"* principle, annotation half — grep- and
  probe-verified absent before this change (the schema-gate suite's
  header credited the half to `UnknownSection`/`UnknownKind`/
  `BadValue`, but those refuse unknown *sections*, unknown *kinds*,
  and mistyped value *shapes*; a misspelled annotation **key** —
  `nod="true"` for `node="true"` — matched no handler and was silently
  dropped: the load succeeded and the annotation never reached the IR;
  a document carrying `unicod=`, `nod=`, and `indexbound=` typos
  passed `syntact check` with exit 0). The loader now walks every
  named entry against its node type's read set — `language`
  (`version`/`extension`/`unicode`/`dialects`/`ir-min`/`ir-max`),
  tokens (`kind`/`node`/`trivia`/`index-bound`), rules
  (`kind`/`node`/`reuse`/`wrap-error`/`allow-ambiguous`/`sync`/
  `insert`/`cold`/`fragile`/`margin`/`dialect`/`element`/`separator`/
  `allow-trailing`/`lbp`/`rbp`/`assoc`) — and refuses the first
  foreign key as `SurfaceError::UnknownAnnotation` at the entry's
  span, so a typo stops at the surface instead of vanishing between
  the surface and the IR (the repo's named-refusal convention applied
  to the loader's own keys). Boundary: a key the loader reads that
  does not apply to the rule's kind (`element=` on a `(seq)` rule)
  stays the §5.1 principle 3 inference-vs-hint concern, deliberately
  not this gate. The grammar LSP surfaces the refusal through the
  existing `error_span` mapping (squiggle at the typo'd entry). Gates:
  `gir-syntax/tests/annotation_gate.rs` (per-node-type refusals with
  span slices, document-order first offender, message shape,
  over-refusal guard loading every declared key on every node type,
  round-trip unchanged, both entry points gated), consumer example
  `crates/cli/examples/annotation_gate.rs`
  (`cargo run -p cli --example annotation_gate`), criterion suite
  `crates/bench/benches/annotation_gate.rs` (`cargo bench -p bench
  --bench annotation_gate`: the fully-annotated load beside the
  refusal path). API snapshot unchanged (the inventory itemizes pub
  items, not enum variants).

### The IR schema version gate — §5.1 principle 5's versioning half

- **gir-ir** + **gir-syntax**: the roadmap's *"Versioned + feature-
  gated. The IR has a schema version; packages declare `ir_min`/
  `ir_max`; unknown annotations are errors, unknown sections are
  warnings (forward-compat)"* principle, versioning half (the
  unknown-annotation/unknown-section half shipped with the loader).
  `gir_ir::SCHEMA_VERSION` is the canonical revision of the typed IR
  shape (`1`; a breaking IR change bumps it). The `language` node
  declares the inclusive range the package accepts — `ir-min=`/
  `ir-max=` decimal keys — and the loader refuses a declared range that
  does not include the loader's schema version
  (`SurfaceError::SchemaRange`, at the `language` node's span, naming
  the declared range and the implemented version); a non-numeric bound
  is a `BadValue` shape error. Forward-compat is the point: keys absent
  means no constraint, so every existing document loads unchanged (the
  semver policy's "new surface syntax must load old documents
  unchanged" rule 4), and the canonical renderer emits both keys back.
  The grammar LSP's hover table documents the keys. Gates:
  `gir-syntax/tests/schema_version.rs` (absent-keys load unchanged,
  declared range parses + renders back, excluding range refuses with
  the right variant, `ir-min` alone gates, straddling range loads,
  shape errors), API snapshot regenerated for the new constant, error
  variant, and `LanguageMeta` fields.

### The Language trait seam — §8's `Language` + §9.5's `AbiTag` contract

- **runtime-core** + all ten packs + **pack-registry** + **codegen-rust**:
  the roadmap's public-API sketch — §8's *"traits (runtime-core)"*
  block (`pub trait Language: Send + Sync { const NAME; const ABI:
  AbiTag; type Green; fn parse(…) }`) and §9.5's *"Generated crates pin
  `runtime-core` by semver + `AbiTag` (compile-time check)"*, both
  grep-verified absent (no `trait Language`, no `AbiTag` anywhere) and
  now landed on the shipped 1.0 shapes. `runtime_core::language` carries
  the seam: `Language` is the trait face of a pack (identity + tag +
  the structural `fn(&str) -> Result<Arc<GreenNode>, String>` parse
  every consumer already drives — the sketch's allocator/`ParseMode`
  signature predates the 1.0 freeze and the §7.2 sink/mode design);
  `AbiTag` is the compat contract — the version pair of the two
  substrates generated code consumes (event protocol, green tree), both
  frozen at 1.0 by the semver policy; `Pinned` is the §9.5
  compile-time check mechanically — a blanket impl gives every
  `Language` a `const PIN: ()` asserting the tag, and one pack-side item
  (`const _: () = <Json as Pinned>::PIN;`) makes a foreign-ABI pack
  refuse to compile; `parse_fn` is the bridge back to the structural
  seams, monomorphized per pack — the `language_seam` bench pins that
  dispatch through it costs exactly what the pack's own fn costs. Each
  of the ten packs gained its marker impl (`packs_json::Json`,
  `packs_toml::Toml`, …) with the pin item; `pack_registry`'s canonical
  `reference()` roster is now built through
  `PackEntry::for_language` (the entry's name is `Language::NAME` — no
  duplicate literal), and the emitted crate carries the §4.3 `lib.rs`
  row: `GRAMMAR_NAME`/`GRAMMAR_VERSION`/`RUNTIME_ABI` public tags plus
  the `Grammar` impl and its pin. Gates:
  `runtime-core/tests/language_trait.rs` (trait face == structural face,
  generic consumers, typed `Err` side, losslessness through the bridge,
  tag semantics), `pack-registry/tests/language_entries.rs`
  (trait-built registry entry-for-entry identical to every pack's own
  structural fn), `codegen-rust/tests/language_emission.rs` (the emitted
  impl, tags, and pin), consumer example
  `crates/cli/examples/language_seam.rs`, criterion suite
  `crates/bench/benches/language_seam.rs`, API snapshot regenerated for
  the new surface.

### The dialect gates — §5.4 row 6's `@dialect` end to end

- **gir-syntax** + **gir-ir** + **descent-lower**: the
  *"`@dialect(name)` gates | all passes | single dialect"* row — with
  §5.2's manifest (*"manifest.kdl … metadata, capabilities, opt-level,
  dialects"*) as the declaration half: the `language` node's
  `dialects="core,lts"` key is this codebase's manifest line, and the
  rule key `dialect="lts"` is the gate. No surface key, IR field, or
  consumer existed (grep evidence: the workspace carried no dialect
  machinery). Now the loader parses the comma-separated `dialects=`
  key (empty names are `BadValue` shape errors) and the per-rule
  `dialect=` gate, the render round-trip emits both, and the IR
  lowering validates the gate as a reference — a rule gating on an
  undeclared dialect is an error at the rule's span, and
  `Grammar::validate` refuses hand-built grammars with undeclared
  gates (`IrError::UndeclaredDialect`). The consumer is the lowering
  funnel's selection seam: `descent_lower::lower_selected(grammar,
  &active)` projects dialect-gated rules out of the ONE descriptor
  program the interpreter runs and the codegen emitter consumes — a
  gated rule takes no kind, no descriptor entry, and no cold slot
  under a selection that omits it; references from active rules drop
  the enclosing `alt` branch (the dialect's shape of the choice) or
  refuse the lowering (a sequence cannot lose a mandatory element —
  `DialectInactive`); an unknown active name, an all-inactive
  alternative set, and an inactive start rule each refuse with their
  own error. `lower()` is unchanged — every dialect active, the §5.4
  default-inference column's single dialect, byte-identical behavior
  for every existing pack. Behavioral gate: the same input parses
  clean under the selection that admits the gated rule and carries
  error regions under the one that does not, both byte-faithful (the
  losslessness invariant holds either way)
  (`descent-lower/tests/dialect_gates.rs`,
  `gir-syntax/tests/dialect_gates.rs`,
  `codegen-rust/tests/dialect_emission.rs` — the emitted `kinds.rs`
  carries the gated rule's constant only under the admitting
  selection). Consumer example `crates/cli/examples/dialect_gates.rs`
  (`cargo run -p cli --example dialect_gates` — one grammar, two
  programs, two parse shapes); criterion suite
  `crates/bench/benches/dialect_gates.rs` (unselected vs selected
  lowering beside the selected parse). The grammar LSP's hover table
  documents both keys, and the API snapshot is regenerated for the new
  surface fields, IR fields + builder + error variant, selection
  entry point, and per-gir-syntax error path.

### The declared lookahead margin — §5.4 row 3's `margin` datum

- **gir-syntax** + **gir-ir** + **descent-lower** + **descent** +
  **codegen-rust** + **incremental**: the *"`@reuse`, `@fragile`,
  `margin`, `context_key` | incremental compiler | statement/block-
  level reuse, 25-char margin"* row's remaining datum. `@reuse`
  shipped with the surface (issue 030), `@fragile` with the fragile
  boundary, the context hash with the region-switch reuse key — but
  `margin` had no surface key, no IR field, no descriptor carrier, and
  §7.7's reuse predicate list (*"A subtree is reusable iff all hold …
  `end + recorded_lookahead_margin < fragment.to` (lezer)"*) had no
  margin consumer. Now the surface key `margin=25` parses (a bare
  integer byte count; non-integer values are `BadValue` shape errors)
  and round-trips, `GrammarBuilder::set_margin` carries it into the
  IR, `RuleDesc::margin` rides the lowering beside `fragile`, and the
  emitted crate exports the annotated `(kind, extent)` pairs in
  `RULE_MARGINS` for its hosts. The consumer is the reuse engine's
  region seam: `Engine::incremental_edit_with_region_margin` takes the
  host's per-node record — the reused region's boundary plus the
  recorded lookahead extent (the conservative v0 reading of the
  declared margin: the whole window is treated as peeked, so the gate
  over-refuses only inside it and is therefore sound) — and refuses
  the reuse credit for an edit whose window intrudes into
  `[end, end + margin)` (`Rejection::LookaheadMargin`, hit/reuse
  counters zeroed, stream still fresh-lex-identical — the issue 030
  equivalence gate). The gate earns its keep exactly where the token
  machinery cannot see the damage: a whitespace-only edit inside the
  peeked gap leaves every token kind and span intact (the plain region
  edit would credit it — `fast_path_hits >= 1`), but the region's
  parse consumed those bytes as lookahead, so a reparse could shape
  the region differently (the lezer strict-mode discipline, §2.8).
  The boundary convention mirrors the engine's own damage
  classification (an edit touching the window's left edge without
  entering it does not refuse), and an existing `RegionSwitch` refusal
  stands. Behavioral gate: the same whitespace edit in the peeked gap
  is credited by the plain region edit and refused by the margin gate
  with an unchanged stream, while an edit beyond the declared margin
  passes through byte for byte
  (`incremental/tests/lookahead_margin.rs`,
  `gir-syntax/tests/lookahead_margin.rs`,
  `descent-lower/tests/lookahead_margin.rs`,
  `codegen-rust/tests/margin_emission.rs`). Consumer example
  `crates/cli/examples/lookahead_margin.rs`
  (`cargo run -p cli --example lookahead_margin` — the annotation →
  descriptor → gate wiring); criterion suite
  `crates/bench/benches/lookahead_margin.rs` (clear pass-through beside
  the refused gap edit). The grammar LSP's hover table documents the
  key, and the API snapshot is regenerated for the new surface field,
  IR field + builder, descriptor field, rejection variant, engine
  method, and emitted export.

### The fragile boundary — §5.4 row 3's `@fragile` end to end

- **gir-syntax** + **gir-ir** + **descent-lower** + **codegen-rust** +
  **incremental**: the *"`@reuse`, `@fragile`, `margin`,
  `context_key` | incremental compiler | statement/block-level reuse,
  25-char margin"* row's `@fragile` half. The IR field shipped with
  issue 030 (`gir_ir::Rule::fragile`, "speculative-parse boundary")
  and `gir-transform`'s inliner already refused to inline fragile
  rules, but the surface could not declare the flag, no descriptor
  carried it, and §7.7's reuse predicate list (*"A subtree is reusable
  iff all hold … `!has_changes && !is_error && !is_missing &&
  !is_fragile`"*) had no fragile consumer. Now the surface key
  `fragile="true"` parses and round-trips (`GrammarBuilder::set_fragile`
  carries it into the IR), `RuleDesc::fragile` rides the lowering, and
  the emitted crate exports the annotated rule kinds in
  `FRAGILE_RULE_KINDS` for its hosts. The consumer is the reuse
  engine's region seam: `Engine::incremental_edit_with_region_safety`
  takes the host's boundary bit and refuses the reuse credit for a
  fragile region (`Rejection::FragileRegion`, hit/reuse counters
  zeroed, stream still fresh-lex-identical — the issue 030 equivalence
  gate; an existing `RegionSwitch` refusal stands, the state gate's
  discipline). Behavioral gate: the same region edit grants the credit
  on a clear root (fast path hits, tokens reused) and refuses it on
  the fragile root with an unchanged stream
  (`incremental/tests/fragile_gate.rs`,
  `gir-syntax/tests/fragile_surface.rs`,
  `descent-lower/tests/fragile_carrier.rs`,
  `codegen-rust/tests/fragile_emission.rs`). Consumer example
  `crates/cli/examples/fragile_gate.rs`
  (`cargo run -p cli --example fragile_gate` — the annotation →
  descriptor → gate wiring); criterion suite
  `crates/bench/benches/fragile_gate.rs` (clear pass-through beside
  the refused region edit). The grammar LSP's hover table documents
  the key, and the API snapshot is regenerated for the new surface
  field, descriptor field, engine method, rejection variant, and
  emitted export.

### The declared insertion sets — §5.4 row 2's `insert=[..]` half

- **gir-syntax** + **gir-ir** + **descent-lower** + **descent** +
  **codegen-rust** + **runtime-core**: the *"`@sync [..]`,
  `@wrap_error`, `insert=[..]` | recovery synthesis | FOLLOW-based
  sync + cost table defaults"* row's remaining third — §5.3's recovery
  block `value { sync=[…] insert=[true, false, null] }`. The IR field
  shipped with the workspace scaffold (`gir_ir::Rule::insert`,
  "missing-token candidates for insertion repairs") and the builder
  seam existed (`GrammarBuilder::set_insert`), but no `.gir` file
  could declare a set and nothing consumed one. Now the loader parses
  the comma-separated `insert="tok,…"` key (empty names are `BadValue`
  shape errors), the IR lowering resolves names against the token
  table (`UnknownRef` for undeclared ones) and rejects trivia tokens
  (trivia never renders into the source, so a trivia marker could
  never fire), and the render round-trip emits `insert="tok,…"`. The
  declared list rides `descent_lower`'s rule descriptors into the
  generated kind space, declaration order preserved — order is
  priority. The engine's missing-marker arm (EOF, or an enclosing
  closer the sync set protects — the §7.5 site) materializes the first
  declared candidate as a *typed* zero-width token at `prev_token_end`
  (a missing `true`, not the opaque `MISSING_KIND` sentinel), and the
  site's provenance names the new `RepairProvenance::DeclaredInsert`
  layer; an empty declaration keeps the generic marker byte-for-byte
  (the §7.5 default the missing-marker suite pins). The emitted parser
  mirrors the same selection line for line, so engine and emitted
  crate stay at parity on declared grammars. Behavioral gate: the same
  malformed `( true )` under the declared set carries a zero-width
  `kw_true` token and the `DeclaredInsert` provenance, while the
  un-annotated grammar keeps the `MISSING_KIND` sentinel and
  `SyncResync` (`descent/tests/declared_insert.rs`,
  `descent-lower/tests/declared_insert.rs`,
  `gir-syntax/tests/declared_insert.rs`,
  `codegen-rust/tests/declared_insert.rs`). Consumer example
  `crates/cli/examples/declared_insert.rs`
  (`cargo run -p cli --example declared_insert`); criterion suite
  `crates/bench/benches/declared_insert.rs` (marker run + lowering,
  declared vs generic). The grammar LSP's hover table documents the
  key, and the API snapshot is regenerated for the new descriptor
  field, surface field, and provenance variant. One honest tradeoff:
  the typed marker is a real token kind, so the tree's
  `ERROR_COST_PER_MISSING` bookkeeping (§7.6) does not see it — the
  error still rides the event stream and the tree's `has_error`, and
  the generic default keeps the sentinel cost for un-annotated rules.

### The declared sync sets — §5.4 row 2's surface half

- **gir-syntax**: the `sync="tok,…"` rule annotation — §5.4's
  annotations-table row *"`@sync [..]`, `@wrap_error`, `insert=[..]` |
  recovery synthesis | FOLLOW-based sync + cost table defaults"* and
  §5.3's per-rule `recovery { pair_list { sync=[","] … } }` shape. The
  inference half shipped with issues 016/026 (`descent_lower::sync_set`
  prefers the declared tokens when present, else the FOLLOW fixpoint)
  and the builder seam existed (`GrammarBuilder::add_sync`), but no
  `.gir` file could declare a set: `gir_ir::Rule::sync` was
  unreachable from the surface. Now the loader parses the
  comma-separated key (empty names are `BadValue` shape errors), the
  IR lowering resolves names against the token table
  (`UnknownRef` for undeclared ones) and rejects trivia tokens (the
  clean feed never carries them, so the site could never fire), and
  the render round-trip emits `sync="close"` — the declared list wins
  over the FOLLOW inference end to end, engine and emitted parser
  consuming the same carrier. The behavioral gate: the same malformed
  input under the declared (narrow) set junk-bumps the offender inside
  the rule that declared the set, while the inferred set treats it as
  a sync site — one error site, no junk region
  (`descent-lower/tests/declared_sync.rs`,
  `gir-syntax/tests/declared_sync.rs`). Consumer example
  `crates/cli/examples/declared_sync.rs`
  (`cargo run -p cli --example declared_sync`); criterion suite
  `crates/bench/benches/declared_sync.rs` (recovery run + lowering,
  declared vs inferred).

### The cold placement — §5.4 row 5's `@cold` end to end

- **gir-syntax** + **gir-ir** + **descent-lower** + **codegen-rust** +
  **descent**: the *"`@cold` on rules | codegen (function placement,
  `#[cold]`) | error paths auto-cold"* row. The IR field shipped with
  the workspace scaffold (`gir_ir::Rule::cold`, "placed `#[cold]` by
  codegen") but nothing set or consumed it. Now the surface key
  `cold="true"` parses and round-trips; `GrammarBuilder::set_cold`
  carries it into the IR; `Lowered::cold_of_rule` (parallel to
  `desc.rules`) hands it to the emitter, which places `#[cold]` on the
  annotated rule's `fn rule_<n>` — and on the emitted
  `recover`/`recover_step` in every emission, the §5.4 default column
  ("error paths auto-cold") plus §2.1's OXC discipline. The
  interpreter's own recovery paths carry the same attribute. Placement
  only: the emitted crate compiles through the
  `emitted_crate_compiles` gate's new cold fixture
  (`cold_annotated_crate_compiles`), and with the attribute lines
  removed the cold and plain emissions are byte-equal
  (`codegen-rust/tests/cold_rules.rs`). Consumer example
  `crates/cli/examples/cold_rules.rs`
  (`cargo run -p cli --example cold_rules`); criterion suite
  `crates/bench/benches/cold_rules.rs` (recovery run + the emission
  itself).

### The ambiguity heatmap — §6.2's fourth output artifact

- **gir-analysis** + **lr-shadow** + **cli**: the determinism report's
  missing artifact — *"ambiguity heatmap:  per-rule conflict density
  over corpus profile"* (§6.2 "Output artifacts (all first-class CLI
  reports)"). Of the four artifacts the score/islands/conflict-report
  trio rendered, the heatmap alone never existed (`grep -rn heatmap`
  matched only the plan doc). The dynamic half rides the shadow
  automaton's own table machine: `lr_shadow::driver::parse_traced` is
  the plain `parse` machine plus a per-state decision recorder
  (`StateVisits` — one decision per loop iteration; outcomes provably
  identical to `parse`), the backend that parses conflicting grammars
  where the descent lowering refuses. `gir_analysis::heatmap::profile`
  runs each corpus document through it and attributes every
  conflict-state decision to the ambiguity marks' rules;
  `AmbiguityHeatmap::compute` joins that with the report's static
  attribution (LL(1) sites + marks per rule) into one row per
  conflict-bearing rule — decisions, density per token, and
  `profiled=false` for rules the corpus never exercised (latent
  ambiguity, not measured ambiguity). `syntact conflicts` grows the
  optional corpus argument (`conflicts grammar.gir FILES…`): each
  document is scanned into the machine's feed (scanning stops at the
  first unmatched character) and profiled; rejected documents still
  count the decisions up to their stop. Deterministic end to end —
  rule-id-ordered rows, byte-stable rendering. Engine gates:
  `tests/heatmap.rs` (density pins 0.400/0.600 over the five-token
  corpus, the unprofiled region, the empty corpus, byte-stable render),
  `lr-shadow/tests/driver_trace.rs` (traced == plain outcomes,
  decision-count invariant), `cli/tests/ambiguity.rs` (the corpus rides
  the same gate; the verdict never softens). Consumer example
  `crates/cli/examples/heatmap.rs`
  (`cargo run -p cli --example heatmap`); criterion suite
  `crates/bench/benches/ambiguity_heatmap.rs` (corpus profile + join
  over the 64-document fixture).

### The conflict-fix suggestions — §6.2's report line / §9.2's block

- **gir-analysis**: the suggested-fix half of the conflict report —
  *"conflict report:    1 shift/reduce in `old_ternary`, suggested fix:
  @pratt(right, 4)"* (§6.2) and §9.2's good-diagnostics block
  (*"suggestion: right-associativity is standard here — @pratt { assoc
  = right } (most languages) or wrap the consequent …"*). The report
  already rendered the two counter-example derivations; the fix was the
  missing half (reconciliation verdict: `partial`). `gir_analysis::suggest`
  classifies each ambiguity mark deterministically: an accepted island
  candidate reports *"island candidate accepted — no fix required"*; a
  shift/reduce contention renders the §9.2 precedence block (right
  associativity, the grouping wrap as the alternative reading); a
  reduce/reduce contention renders the factoring path with the
  `allow-ambiguous="true"` island route (ADR-007). Each ambiguity now
  implements `Display` (mark line, two derivations, suggestion), so
  `syntact conflicts` output carries one fix block per contention.
  Gates: `tests/suggest.rs` pins the §9.2 wording on a dangling-else
  shift/reduce fixture, the factoring/island wording on the reduce/
  reduce fixture, the no-fix wording on the annotated fixture, one
  block per ambiguity, and byte-stable rendering.

### The missing markers — §7.5's missing-item tail

- **descent** + **codegen-rust**: the §7.5 recovery sentence's last
  clause — *"Missing mandatory items become **missing markers** with
  empty spans at `prev_token_end` (biome/ruff)."* The tree layer has
  consumed such markers since the §7.6 bookkeeping work (the
  [`MISSING_KIND`] sentinel rides [`ERROR_COST_PER_MISSING`], renders
  zero-width, and the pack-LSP outline squiggles it), but no producer
  existed: the engine's EOF/sync-protected recovery branch closed an
  empty ERROR node instead. Now the branch emits the marker — a
  zero-width [`MISSING_KIND`] token event with a clean-range entry at
  `prev_token_end` — and only placeable garbage (tokens the sync set
  does not protect) still lands in an ERROR wrap. The diagnostics
  contract is unchanged: one `Event::Error` + one [`ErrorSite`]
  (severity, sync-fallback provenance, the mismatch-point expectation)
  per missing item, so hosts render the same "expected one of …"
  clause. The generated parser mirrors the engine line for line, so
  the emitted-crate parity holds byte for byte on the malformed corpus
  (`emitted_crate_compiles.rs`); `json_parity.rs`'s malformed gate now
  pins the split — markers for `{"a": }`/`[1, 2`/`[`, ERROR nodes for
  `tru`/`@#$` — and stays byte-faithful through the tree integration.
  Engine gates: `tests/missing_markers.rs` (marker at EOF, marker at a
  sync site leaves the closer unconsumed, the fused superinstruction
  run equals the generic run, tree render lossless + exactly one
  [`ERROR_COST_PER_MISSING`] cost). Consumer example
  `crates/cli/examples/missing_markers.rs`
  (`cargo run -p cli --example missing_markers`); criterion suite
  `crates/bench/benches/missing_markers.rs` (recover run 6.6 µs small /
  59.7 µs medium; marker-bearing tree build+render 17.5 µs small /
  160.8 µs medium over the 16/160-object fixtures).

### The red-layer zipper cursor — §7.6's red half / §8's `.red()`

- **runtime-core**: [`view::red`] — the §7.6 sentence *"Red layer:
  RA-style refcounted zipper cursor (parent/index/offset), created on
  traversal, freed at rc 0 — the default and cheapest view"* and the
  §8 sketch's `parsed.tree().red()` line. Issue 008 shipped the green
  half (builder, interning, render); the navigation layer never
  landed — `view` had only the forward-only [`GreenCursor`], and every
  parent/sibling/span query degenerated into an O(subtree)
  [`node_span`] re-walk. [`RedNode`] carries the traversal-derived
  state instead: each cursor step holds `(parent, index, offset)` as a
  refcounted link (one `Arc` per step, ancestors shared), so
  [`parent`]/[`child`]/[`next_sibling`]/[`prev_sibling`]/[`span`] are
  O(1), token leaves surface per-position through [`tokens`] with
  ranges from the same accumulated offsets, and [`is_error`]/[
  `is_missing`] project the sentinels the LSP outline greps for. The
  zero-`unsafe` kernel posture holds (no `NonNull` parent tricks — the
  green layer is already fully `Arc`-shared). The gate
  (`tests/red_cursor.rs`) pins the span agreement with the green-side
  recomputation on every walked node, the `parent.child(index)`
  pointer roundtrip, the rc-0 release after cursors drop, and the
  error-flag projection on a malformed document. Consumer example
  `crates/runtime-core/examples/red_zipper.rs`
  (`cargo run -p runtime-core --example red_zipper`); criterion suite
  `crates/bench/benches/red_cursor.rs` pairs with `green_cursor.rs` —
  the zipper descent with span queries runs 3.99 µs small / 52.2 µs
  medium / 1.00 ms steady against the per-node re-walk baseline's
  18.9 µs / 2.33 ms / 120 ms (4.7×/45×/120× on the shared fixtures).

### The per-node error bookkeeping and the change marks — §7.6

- **runtime-core**: [`tree`] — the §7.6 bookkeeping sentence: *"Error/
  recovery bookkeeping per node: `error_cost: u32` and `has_changes`
  bit maintained bottom-up — exactly the fields tree-sitter's
  changed-range diff and reuse checks consume."* [`GreenNode`] gains
  both. [`error_cost`] sums bottom-up in the builder's existing single
  scan — tree-sitter's cost constants ([`ERROR_COST_PER_RECOVERY`] =
  500 per ERROR region + one per skipped byte,
  [`ERROR_COST_PER_MISSING`] = 110) — and is content-derived, so
  equality and interning ignore it (equal children already imply equal
  cost; the intern keys stay unchanged). [`has_changes`] is the edit
  bit: [`TreeBuilder::with_changed_ranges`] takes the edit's byte
  ranges, every leaf intersecting one is flagged, and the bit ORs
  bottom-up onto every ancestor. It is edit metadata, not content —
  excluded from equality and interning exactly like `parse_state` (an
  interned instance's canonical bit can only make a consumer more
  conservative; a lost pruning degrades to a full comparison, never a
  wrong answer).
- **incremental**: [`tree_diff`] — the consuming half of the sentence:
  [`diff_trees_marked`] prunes pairs whose BOTH bits are false (the
  edit-application invariant: sources byte-identical outside the marks
  ⇒ untouched, byte-identical content — the tree-sitter
  get_changed_ranges shape). The full walk keeps its exact contract;
  the gate (`tests/change_marks.rs`) pins marked ⊆ full, exact
  equality on drift-free (same-length) edits, the pruning's engagement,
  and the common edit shapes' exact reports — engine-driven
  (`Outcome::changed` as the new-side marks, the edit's original range
  as the old-side marks) over the JSON pack's own lexer. The
  steady-state bench measures the win: marked 17.5 µs vs full 312.7 µs
  on the single-token edit (`tree_diff/single_token_edit_marked`),
  ~17.9× fewer pairs. Consumer example
  `crates/cli/examples/changed_ranges.rs`
  (`cargo run -p cli --example changed_ranges`); API snapshot
  regenerated.

### The expected-set diagnostics — §7.5 / §9.2

- **runtime-core**: [`diagnostic`] — the §7.5 diagnostics sentence the
  plan quotes and §9.2 calls the adoption battleground: *"every error
  event carries the expected set from the shadow state (rendered
  \"expected one of `;`, `}`, end of input\" — biome's
  `expected_token_any` format), a severity, and repair provenance."*
  Until now every parse diagnostic in the workspace resolved to the one
  constant `DIAG_SYNTAX => "syntax error"` (engine `recover`/`recover_step`
  and all ten packs' funnels); the `TokenSet` expected-set currency sat
  unused for rendering. The machinery: [`ExpectedToken`] (kind + display
  spelling), [`ErrorDetail`] (base message, composed static display text,
  severity, provenance, expected set, end-of-input flag),
  [`render_expected`] (the plan's clause format verbatim — the parity
  test pins the static text to it so hand-written messages cannot
  drift), [`render_detail`] (`base — clause`), and [`ErrorSite`] — the
  engine-side carrier.
- **descent**: [`engine`] — the descent analogue of the shadow state's
  per-state shiftable set: `Desc::first_set` (FIRST over patterns with a
  cycle-guarded rule walk) plus the engine's mismatch-point expectation
  (`expected_here`, overwritten at every `Tok`/`Peek`/`PeekSet` failure,
  unioned across exhausted `Alt` attempts, mirrored inside the fused
  superinstruction shift so the fused run stays byte-equal). Every
  `Event::Error` the run emits gains one
  [`Run::error_sites`] entry — severity, which recovery layer fired
  (sync fallback vs the recover step), the expected kinds, and whether
  end of input is acceptable at the error point. Events are unchanged;
  the side table is additive.
- **packs** (all ten): per-site (json) / per-funnel-class (the other
  nine — the funnel's documented sync set) static `DIAG_DETAILS` tables;
  `error_message` now resolves through the table (the enriched text
  flows through `syntact trace`'s region kinds unchanged in shape),
  `error_detail` exposes the structured form, and each pack's tests pin
  message ↔ detail parity across the table and the corpus. JSON — the
  differential oracle — carries per-site sets (missing `:`, value
  position, object element/EOF, array EOF); the json parity test also
  pins the full recovery sequence of `{"a" 1}` (colon → value → object
  EOF). Suite: `crates/bench/benches/diag_expected.rs` (clause render,
  resolve+render, snippet render); consumer example
  `crates/cli/examples/expected_diagnostics.rs`
  (`cargo run -p cli --example expected_diagnostics`); API snapshot
  regenerated.

### The emitted crate's PGO pipeline — §6.1 pass 13 / issue 045's named gap

- **codegen-rust**: [`descent`] — issue 045's "Remaining gaps (named,
  not done)" tail: "**PGO** — the emitted crate is not PGO-instrumented
  (roadmap §6.1 pass 13); the perf numbers above are unprofiled release
  builds." The emitter now ships the pass-13 pipeline as two artifacts
  inside every generated crate — `pgo/manifest.kdl` (the pipeline data
  of record: crate, grammar, profile dir, profdata, phases, train
  corpus) and `pgo/pgo.sh` (instrument → train → merge → use, run from
  the crate root) — mirroring the `syntact pgo` command's shapes for
  the pack target. The train phase drives the crate's OWN test suite
  under the instrument flags (the cargo-pgo shape): every parsing test
  — the consumer's parity corpus, as the issue-045 gate appends —
  exercises the generated `parse`/`parse_events` under instrumentation,
  so the profile lands on the real parse path with no separate training
  harness; the crate is a library with no binary, so there is no bench
  phase (the cli::pgo precedent: a target without a suite plans the
  four profile phases instead of a script that cannot run). Emission is
  byte-stable per grammar (ADR-013), the script is `sh -n`-gated, and
  the integration gate now writes the artifacts into
  `target/codegen/json/` with the rest of the crate. `syntact build`
  consumers get the pipeline automatically (the command writes every
  emitted file). Tests `crates/codegen-rust/tests/
  emitted_pgo_pipeline.rs`; API snapshot unchanged (both renderers are
  private emitter helpers).

### The region-switch reuse key — §16.C.2's context-hash half

- **incremental**: [`engine`] — the context-hash half of the per-region
  grammar switch, the CHANGELOG's own named "remains future work" from
  the switch entry below: region reuse keyed on the switch, through the
  `ContextHash` seam. A region's token stream is produced under the
  pack the switch resolved (its own kind space); reparsing that stream
  is sound only when the fresh walk runs under the SAME pack.
  [`ContextHash::region`] digests the resolved pack (a domain tag
  distinct from the flank tags, so a region key never collides with a
  token-flank key); [`Engine::incremental_edit_with_region`] refuses
  the reuse credit on a key disagreement ([`Rejection::RegionSwitch`],
  hit/reuse counters zeroed — lezer's strict context-hash refusal,
  §2.8: "strict mode refuses reuse when hashes differ") while the
  returned stream stays fresh-lex-identical (the issue 030 equivalence
  gate) — the refusal is the caller's signal to drop the old region
  tree and parse the region fresh under its new pack. Equal keys are
  byte-for-byte pass-through. The §16.C.2 sentence "per-region grammar
  switch with context hashes" is now true on both halves.
  Micro-debt in the same type: `ContextHash::around`'s flank digest
  truncated kinds to one byte (`u8::try_from(..).unwrap_or(0)` — kinds
  ≥ 256 collapsed onto kind 0); it now digests the full `u16`
  little-endian, so no pack's kinds collide in the flank hash.
  Suite: `crates/bench/benches/region_reuse.rs` (`cargo bench -p bench
  --bench region_reuse`; equal-key pass-through vs switched refusal vs
  the key derivation); examples `crates/cli/examples/region_reuse.rs`;
  tests `crates/incremental/tests/region_gate.rs` (the gate contract) +
  `crates/cli/tests/region_reuse.rs` (registry switch → gate, end to
  end: a zero-byte region edit still refuses across a `json` → `toml`
  switch); API snapshot regenerated.

### The parse-state reuse contract — §7.4/§7.6/§7.7/ADR-005, issue 045's named remaining gap

- **lr-shadow**: [`stamp`] — the §7.4 "parse states ride along" derivation the
  plan named and issue 045 listed under "Remaining gaps (named, not done)":
  `shift_states` replays the resolved `action`/`goto` tables and records the
  pre-shift state per token (tree-sitter's per-node `parse_state`,
  `subtree.h:110-153`) — deterministic, total, rejection-identical to the
  driver's `StepError`, and off the descent hot path (§7.4's own rationale).
- **runtime-core**: [`tree`, `sink`] — the ADR-005 per-node contract:
  `GreenNode.parse_state` (content-insensitive equality and interning — a
  state mismatch can only reject reuse, so content sharing stays sound), the
  additive `Sink::enter_state` stamp hook, `start_states` (each node takes
  its first token's pre-shift state; tokenless nodes stay unstamped), and
  `drive_sink_with_states`.
- **descent**: [`green_tree_with_states`] — the tree wire-up: the run + the
  shadow stamps build the stamped green tree; the plain `green_tree` is the
  empty-stamp case. **incremental**: [`Engine::incremental_edit_with_states`]
  — the §7.7 state gate: every surviving token's recorded state must equal
  the fresh walk's state at the aligned position; a disagreement refuses the
  reuse credit (`Rejection::StateMismatch`, hit/reuse counters zeroed —
  tree-sitter rejecting a node whose stored `parse_state` no longer matches
  the stack top) while the returned stream stays fresh-lex-identical. The
  gate catches grammar-revision drift (old stamps under a different walk
  than the fresh states).
  Suite: `crates/bench/benches/parse_state.rs` (`cargo bench -p bench --bench
  parse_state`; stamped tree ≈ plain tree, the gated edit documents its
  fresh-walk cost); example `crates/cli/examples/parse_state_reuse.rs`;
  tests `crates/lr-shadow/tests/stamp.rs`, `crates/runtime-core/tests/
  parse_state.rs`, `crates/incremental/tests/parse_state.rs`,
  `crates/descent/tests/parse_state.rs`; API snapshot regenerated.

### The per-region grammar switch — §16.C.2's unresolved default

- **pack-registry**: [`parse_code_regions`] — §16.C.2's default answer
  ("per-region grammar switch with context hashes") was tracked but never
  resolved and no code referenced injection; the markdown host now reports
  its fenced regions (`packs-markdown::code_fences`) and the registry
  switches each fence's info string to the registered pack (by `languageId`,
  then extension): every region gets its own lossless tree in the region
  pack's own kind space — the seam never merges kind spaces. Unregistered
  languages and bare fences stay host text; hosts without a region model
  switch nothing. The context-hash half (region reuse keyed on the switch)
  hooks the incremental engine's `ContextHash` seam and remains future work.
  Suite: `crates/bench/benches/code_regions.rs` (`cargo bench -p bench
  --bench code_regions`); example `crates/cli/examples/code_regions.rs`;
  tests `crates/pack-registry/tests/code_regions.rs` + the markdown
  detector gates in `packs/markdown/src/tests.rs`; API snapshot regenerated.


### The query-determinism fuzz invariant — §11.1.5e

- **cli**: [`fuzz`] — the §11.1.5e invariant the harness's own doc had
  scoped out: every mutant's event stream is matched with one compiled
  wildcard probe (`( _ @n )` — every node matches, so matching,
  capture binding, dedup, and span computation run on every stream;
  no kind names, so the probe is pack-agnostic) — the pull cursor
  twice, the streaming sink once, and the match lists must agree: same
  bytes → same query matches through either §7.8 consumer, over every
  registered pack's mutant streams (the query crate's parity suite
  pins JSON only; the harness widens it to all ten packs). Probe
  panics report under `safety` (the harness discipline); stream
  validation failures too. The report gains a `query-determinism`
  checks row; the fuzz doc, README row, and the `Command::Fuzz` doc
  name all six families. Suite: the `cli_fuzz` criterion bench now
  exercises the sixth family; tests
  `crates/cli/tests/fuzz.rs::query_determinism_invariant_runs_per_mutant`
  pins the per-mutant count.

### The playground serve command — §9.1 row 10

- **cli**: [`playground`] — the §9.1 row 10 `syntact playground`
  command, the plan's local web UI row and the one CLI row issue 038's
  service left unwired: bind `--host`:`--port` (loopback + ephemeral by
  default), print the ready banner (text or `--json`), and serve the
  issue-038 registry-backed parse service — `GET /packs` lists the
  ten-pack roster (issue 046), `POST /parse {pack, source}` parses
  through any shipped pack — until the shutdown flag is set, with the
  `--max-request` 413 bound carried at CLI granularity. All routing
  and JSON policy stays in the pure `playground_server::route` (the
  issue-038 division); the command only binds, banners, and moves
  bytes. Suite: `crates/bench/benches/cli_playground.rs` (`cargo bench
  -p bench --bench cli_playground`); example
  `crates/cli/examples/playground_serve.rs`; tests
  `crates/cli/tests/playground.rs` (loopback round-trips) +
  `crates/cli/src/lib.rs` argument-parse gates; README command row +
  API snapshot regenerated.

### The green-tree interning dedup — §7.6 interning bullet / ADR-004 / issue 008

- **runtime-core**: [`NodeCache`] — the §7.6 whole-node hash-consing the
  plan names and issue 008's outcome already claimed: equal-content
  subtrees now intern to ONE `Arc<GreenNode>` (the structural-sharing
  substrate rowan measures at ~17% fewer allocations on repetitive
  files). The substrate is position-independence: token leaves carry
  `kind` + `text_len` (no absolute `Range`), and every byte range is
  derived top-down — `render`/`render_from`, `token_ranges`/
  `token_ranges_from`, the view cursor and visitor, the diff walk, the
  query index, the LSP outline, the typed views, and every pack's shape
  assertions now compute offsets from a running cursor. The cache is
  two-phase with zero heap on the probe path: a shape's first occurrence
  inserts a `Seen` marker, the second promotes it to an armed canonical
  (one retained content box), later occurrences byte-verify against it —
  unique shapes never pay a byte of retention (the dhat budget gates
  stay green), repetitive shapes converge on one `Arc`. Keys are fixed-
  size `Copy` signatures with precomputed digests (a collision can only
  miss, never merge), the >3-children cutoff is rowan's measured
  trade-off, and the builder consumes the cache through the unchanged
  `with_source` signature. The root interns at `finish`, so the trivia
  tail + EOF participate in its key. Stats (`CacheStats`,
  `NodeCache::stats`) are the observability seam. Caches are
  single-parse and `!Sync` by design (as the descent engine and pack
  reference parsers already document); one cache MAY be shared across
  parses of equal content — `tree/build_shared_cache` guards the
  amortization. Suite: `crates/bench/benches/interning.rs`
  (`cargo bench -p bench --bench interning`); example
  `crates/runtime-core/examples/interning.rs`; tests
  `crates/runtime-core/tests/tree_interning.rs`; API snapshot
  regenerated for `tree`.

### The rowan-compatible view — §7.6 layout bullet tail

- **runtime-core**: [`rowan`] (crate feature `rowan`) — the §7.6
  "ThinArc-based rowan-compatible view ... for ecosystem
  compatibility", previously absent from the tree entirely:
  `to_rowan(&GreenNode, &Source)` converts our interned green tree into
  a rowan `GreenNode` — rowan's ThinArc (header + contiguous child
  slice) representation. Kinds map by raw u16 (sentinels verbatim),
  token text is sliced at derived per-occurrence offsets (interned
  subtrees convert correctly at every occurrence), and trivia leaves
  are ordinary rowan tokens. ADR-012 thin-wrapper posture: the kernel
  stays rowan-free; the opt-in feature is the only meeting point.
  Suite: `crates/bench/benches/rowan_view.rs`
  (`cargo bench -p bench --bench rowan_view`); example
  `crates/runtime-core/examples/rowan_view.rs` (`--features rowan`);
  tests `crates/runtime-core/tests/rowan_view.rs` (`--features rowan`).

### The bench budget report — §9.1 row 4 / §10.1 / §10.2

- **cli**: [`bench`] — the §9.1 budget report command, the fourth row of
  the plan's CLI list and its still-missing deliverable: per-document
  full-parse and events→green tree-build medians (median of `--iters`
  timed runs, default 20) judged against the §10.1 budget rows the
  pack-registry seam can actually measure — full parse ≤6 ns/B on JSON
  and tree build ≤4 ns/node — plus the losslessness sanity gate
  (§3.3). Budgets are judged only in release builds (the §10.1 numbers
  are x86-64 release budgets; debug rows report `pass: null`). The
  §10.2 report artifact: `--save-baseline <DIR>` writes
  `bench-report.json`, `--baseline <FILE>` reloads one and prints
  per-document deltas. `.gir` grammars are a named refusal (budgets are
  per-pack numbers; generated crates bench through `cargo bench -p
  bench`). The §10.1 lexing row (≤2.5 ns/B) is NOT wired —
  `parse_events` folds lexing into event construction, so the row stays
  with the bench crate's phase attribution rather than shipping a
  mislabeled number. Suite: `crates/bench/benches/cli_bench.rs`
  (`cargo bench -p bench --bench cli_bench`); example
  `crates/cli/examples/bench_report.rs`; tests
  `crates/cli/tests/bench.rs`; API snapshot regenerated for
  `cli::bench` + `Command::Bench`.

### The fuzz invariant harness — §9.1 row 8 / §11.1.5 a–d

- **cli**: [`fuzz`] — the §9.1 `fuzz` command, the eighth row of the
  plan's CLI list and its still-missing deliverable: the §11.1.5
  invariants run deterministically over mutated seed documents through
  any registered pack — safety/panic-freedom (catch_unwind accounting),
  lexer determinism (two `parse_events` runs agree), incremental
  equivalence (the mutation rides [`incremental::Edit`]; the engine's
  spliced token stream must equal a fresh lex — the engine's contract),
  losslessness (`render(parse(x)) == x`, error regions included),
  recovery determinism (two parses, deep-equal trees). Fixed-seed
  xorshift: same seed → same mutants → same report; std-only, no
  nightly cargo-fuzz dependency, runnable under `cargo test
  --workspace`. Violations exit FAIL with seed/case provenance;
  `.gir` grammars are a named refusal (matching `bench`). Suite:
  `crates/bench/benches/cli_fuzz.rs` (`cargo bench -p bench --bench
  cli_fuzz`); example `crates/cli/examples/fuzz_smoke.rs`; tests
  `crates/cli/tests/fuzz.rs`; API snapshot regenerated for `cli::fuzz`
  + `Command::Fuzz`.

### Generated incremental reuse — issue 045's parse_state gap / §7.7

- **codegen-rust / generated-json**: the emitted parser crate ships the
  §7.7 reuse seam — issue 045's named remaining gap ("the emitted
  parser does not yet stamp `parse_state` for incremental reuse
  (roadmap §7.7); the generated code is full-parse only") is closed
  under the repo's established §7.7 mechanism, the token-margin reuse
  engine (issue 030), which the emitted crate now wires over its own
  clean-feed token stream. The lowering extracts the grammar's
  bracket-literal block families (`{}`/`[]`/`()` in fixed family
  order) as [`Lowered::bracket_pairs`] — both sides must be declared
  literals; the emitter emits them as [`BRACKET_PAIRS`] and a new
  `src/incremental.rs` module: [`incremental_edit`] (margin-window
  fast path) and [`incremental_edit_with_brackets`] (the §7.7
  balanced-block accelerator) over a `FeedLexer` adapter on
  `scanner::feed`, re-exported at the crate root next to
  `parse`/`parse_events`/`green_tree`. No second reuse engine: the
  emitted crate depends on `incremental` the way it already depended
  on `runtime-core` + `lexgen` (the substrate-reuse posture, ADR-013).
  The §7.7 equivalence gate holds end-to-end on both surfaces:
  `crates/generated-json/tests/incremental_reuse.rs` (the workspace
  copy — single-token splice, multi-token block splice after the
  margin predicate's `MultiTokenDamage` rejection, equivalence through
  recovery regions, changed ranges pinned to the edited token) and the
  standalone-crate gate's `incremental_seam` module
  (`crates/codegen-rust/tests/emitted_crate_compiles.rs` — the emitted
  crate cargo-tests its own seam). Criterion groups
  `generated/incremental/margin` vs `generated/incremental/full_relex`
  in `bench/benches/generated_json.rs`; consumer example
  `crates/bench/examples/generated_incremental.rs`
  (`cargo run -p bench --example generated_incremental`); the codegen
  book chapter documents the emitted module; API snapshot regenerated
  for `Lowered::bracket_pairs`.

### The downstream query layer — §7.8 / §12.2 p3d / §16.C.5

- **runtime-core**: [`query`] — the salsa downstream layer, the
  still-open code item of the plan's §12.2 status note ("Still open:
  §7.8's salsa downstream layer — the LSP document model covers derived
  data without salsa"). Downstream derived data (symbols, scopes-lite,
  folds) now lives behind salsa tracked queries over green trees, with
  durability-tiered file inputs and revision-driven invalidation — the
  RA/ruff-`ty` pattern §7.8 names, behind ADR-012's "depend for: salsa".
  [`SourceFile`] is the input: the text is written once through the
  builder with an explicit [`salsa::Durability`] tier and re-tiered per
  write through the generated setter — never mutated in place, so
  invalidation is owned by salsa revisions, not the tree layer. The DB
  side is the [`DownstreamDb`] trait: the pack's parse entry
  ([`query::ParseFn`] — the `pack_registry::ParseFn` shape kept
  structural so the kernel does not depend on the registry) plus the
  node kinds promoted to each derived product. Queries:
  [`query::parse_tree`] (the tracked parse, LRU 128 — the RA value
  §2.3 cites; the pack's structural `Err` surfaces as
  [`query::ParseFailure`]), [`query::index`] (one DFS per text version:
  positioned nodes with parent links and first-significant-token
  spans), and the filters over that memoized layer — [`query::symbols`]
  (named by the first significant token, the pack LSP outline's rule),
  [`query::folds`] (line bounds through the input layer's line index),
  [`query::scopes`] (the scopes-lite tree: nearest scope-kind ancestor
  parents, document order). Cross-file isolation is the §7.8 sentence
  verbatim, gated in `crates/runtime-core/tests/query_downstream.rs`:
  editing file A recomputes A and leaves file B's memoized query
  untouched (returned `Arc` identity unchanged); input writes bump the
  revision unconditionally (no value dedup in salsa's setter — same
  text, same derived data, fresh computation). The editor-shaped
  consumer of the same derived data remains the pack LSP's document
  model; this module is the programmatic seam. Salsa 0.28.2 is pinned
  by its own `rust-version = 1.85` — the workspace MSRV holds. Note:
  `runtime-core` now carries an explicit `[lints]` table (mirroring the
  workspace one) because salsa 0.28's input-struct macro emits three
  undocumented `pub` items (`new`, `builder`, the field setter — field
  docs forward to getters only, and salsa master has the same gap), so
  `missing_docs` relaxes to `allow` for this crate alone; every
  hand-written item stays documented.
- Consumer example `crates/runtime-core/examples/downstream_query.rs`
  (`cargo run -p runtime-core --example downstream_query`); criterion
  suite `crates/bench/benches/downstream.rs` (cold parse/derive,
  memoized re-query, and the revision-driven recompute after an edit);
  API snapshot regenerated.

### Viewport parsing — §8 `parse_partial` / §2.8 / the mode glossary

- **runtime-core**: [`partial`] — the `parse_partial` seam of the §8
  API sketch ("lezer stopAt analogue"), the mode the glossary lists and
  the §12.3 P3 gate asks to "work": viewport parsing over the event
  protocol. The event stream makes the viewport a stream-level
  transform rather than a parser mode: [`partial::cut_events`] cuts a
  pack's raw event stream at a visible-end offset — every token beyond
  the viewport drops, the still-open `Start`s close with synthesized
  `Finish` events so the truncated stream stays `process()`able, and
  the open count mirrors `process`'s forward-parent flattening (a
  chain folds into ONE node; hops do not open their own). The cut
  never splits a forward-parent chain (the §2.3 precede wrap): when a
  kept `Start`'s chain target lies beyond the natural cut, the cut
  extends past the target, keeping the crossing token with it.
  [`partial::build`] wraps the cut in the caller's pack-conventional
  root, slices the trivia records to the covered prefix (a record
  ending exactly at the resume offset survives — the trailing-space
  convention), and drives the tree builder over the sliced source, so
  the partial tree renders the covered prefix byte-for-byte with the
  builder's zero-width EOF landing at the resume point.
  [`PartialParse::resume_offset`] names the first token beyond the
  viewport — the point an editor's next viewport pass resumes from.
  Gates in `crates/runtime-core/tests/partial_viewport.rs`: the prefix
  render, the full-viewport cut reproducing the fresh parse exactly
  (tree equality with the pack's `parse`), mid-token resumes, the
  empty viewport, the chain-extension cut, and trivia byte-faithfulness.
- Consumer example `crates/runtime-core/examples/partial_viewport.rs`
  (`cargo run -p runtime-core --example partial_viewport`); criterion
  suite `crates/bench/benches/partial.rs` (quarter/half/three-quarter/
  full cut points — the transform is linear in the kept prefix); API
  snapshot regenerated.
- **runtime-core**: micro-debt — [`diagnostic::TokenSet::kinds`] no
  longer silently aliases an impossible overflow to kind 0
  (`unwrap_or(0)` → documented `expect`; the 192-bit set caps kinds at
  191, inside `u16`, so the default was unreachable and, if it ever
  fired, wrong data).

### GLR island executor — §7.4 / §12.2 / ADR-007

- **lr-shadow**: [`island`] — the island executor, the runtime for the
  regions the analyzer marks ambiguous and the still-open half of the
  plan's §7.4 GLR-islands item ("the island executor — the arena GSS
  with fork/merge caps and the descent-engine integration — does not",
  §12.2's status note). [`island::parse`] runs a level-order sweep over
  the same shadow automaton as the [`driver`]: an arena
  graph-structured stack whose nodes share parent tails on fork (no
  per-version stack copies), forks derived from the automaton's recorded
  conflicts (the table's kept action plus the displaced reductions
  recomputed from the full item set — synthetic ε/ε resolutions never
  fork), deterministic merge on equal `(state, position, cost)` — the
  cheaper derivation survives, equal costs keep the first-discovered
  node — with a merge that adds a genuinely new parent edge to a
  settled node re-queued so the enriched graph keeps parsing (this is
  what unwinds right-recursive lists through the self-goto states a
  canonical LR(1) build interns once). Fork/merge caps:
  [`island::MAX_VERSIONS`] (tree-sitter's MAX_VERSION_COUNT bound,
  prune costliest-first with latest-spawn tie-breaks) and a work-budget
  step bound (the §7.5 posture — never a wall clock). The outcome is
  the verdict plus the winning version's derivation
  ([`IslandRun::ops`]) and the fork/merge statistics — the same
  verdict-shaped contract [`driver::parse`] hands the oracle.
  Gates: the shift-wins-resolved table dead-ends on the ambiguous
  nested-pair derivation while the island accepts it; reduce
  derivations converging on one goto state merge; determinism
  (`tests/island.rs`), the version cap changing the verdict when
  tightened, the step budget, and unambiguous grammars running one
  linear stack.
- **descent**: [`island`] — the executor's descent-engine integration:
  [`island_over_feed`] runs the executor over the ENGINE's own feed
  contract (the `&[(u16 kind, Range<u32>)]` slice [`parse_events`]
  consumes) through [`LookMap`], the kind → terminal bridge that mirrors
  the cross-backend oracle's convention (stranger terminal for scanner-
  unmatched and trivia kinds). One feed, three backends: the descent
  verdict, the table verdict, and the island verdict answer over the
  same tokens — `tests/island.rs` gates the agreement on the JSON
  fixture (clean engine derivation == table accept == island accept,
  zero forks) and the rescue on the annotated nested-pair grammar
  (engine cleanly derives, table dead-ends, island forks and matches
  the engine).
- Consumer example `crates/lr-shadow/examples/island_exec.rs`
  (`cargo run -p lr-shadow --example island_exec`); criterion suite
  `bench/benches/island.rs` (the JSON linear GSS + the ambiguous
  fork/unwind fixture); API snapshot regenerated.

### Analyzer ambiguity marking — §6.1 pass 4 / §6.2 / ADR-007

- **lr-shadow**: [`ambiguity`] — the shadow automaton's recorded
  conflicts attributed back to GIR rules through production origins
  ([`ambiguity_marks`]). Each [`AmbiguityMark`] carries the contended
  terminal (pseudo-EOF included), the resolution kind, the two
  contending productions (the counter-example derivations §6.2 asks
  the ambiguity report to carry), and the states where the contention
  arose. Attribution policy: the first declaring origin of the
  contending pair; contentions between lowering-synthetic productions
  (the ε/ε and ε-vs-shift resolutions of `Opt`/`Rep` expansion) stay
  the lowering's business and never surface as author-facing marks.
  Output is a deterministic function of the automaton (grouped by
  `(rule, term, kind)`, sides deduped, states ascending).
- **gir-analysis**: the determinism report gains the ambiguous verdict
  — [`Backend::GlrIsland`] plus [`Ambiguity`] entries — through
  [`DeterminismReport::compute_with_ambiguities`]. Marks propagate to
  enclosing regions (§6.2 "the automaton restricted to that region"),
  and the `@allow_ambiguous` annotation reclassifies an annotated
  table-fallback region as a GLR island candidate so the build
  continues; unannotated regions keep the fallback and render their
  two derivations in the report (`ambiguity rule …` / `interp #1:` /
  `interp #2:` lines).
- **gir-ir / gir-syntax**: the `@allow_ambiguous` annotation lands as
  `Rule.allow_ambiguous`, the `allow-ambiguous="true"` surface
  property, and a canonical-renderer emission — old documents render
  unchanged (the semver-policy surface freeze).
- **cli**: `syntact conflicts` reports through the automaton and
  accepts annotated ambiguous regions (`island candidates: N region(s)
  accepted (@allow_ambiguous)`); `syntact build`'s summary prints the
  `ambiguities: N region(s) recorded; islands: M accepted` line when
  marks exist. Pinned end-to-end: the unannotated ambiguous fixture
  fails `conflicts` with both derivations rendered, the annotated one
  passes (`crates/cli/tests/ambiguity.rs`).

### Token-class inference — §6.1 pass 7

- **lr-shadow**: [`token_class`] — the pipeline's pass 7 ("group tokens
  never distinguished in any parser state", the tree-sitter
  `ts_symbol_map` idea, extended). [`TokenClasses::compute`] reads each
  token's action column over the resolved LR(1) table (states in
  discovery order, `Shift`/`Reduce`/`Accept` keyed for equality) and
  groups identical columns: declared-but-unreferenced tokens (reserved
  keywords, lexer-only spellings) collapse into one
  never-distinguished class, used tokens keep their column, and the
  pseudo-EOF sentinel never enters a class. The extension beyond the
  upstream map: the grouping is *checked* — same-class tokens are
  machine-indistinguishable, so mapping a feed to class representatives
  must preserve the table-driven driver's verdict, pinned end-to-end
  against [`driver::parse`] (`tests/token_class.rs`: dead-token
  grouping, distinguished singletons, representative/`class_of`
  resolution, class ordering, EOF exclusion, driver substitution).
  Classes order by representative, members keep declaration order, the
  computation is deterministic for a given `(automaton, grammar)` pair.
- **cli**: [`syntact build`]'s front-half summary prints the pass-7
  line — `token classes: N tokens -> M classes (K never
  distinguished)` — so dead token-table weight is visible at build
  time. Book chapter `docs/book/token-classes.md` with the
  `token_class` recipe compiled by the docs gate; criterion suite
  `bench/benches/token_class.rs`; consumer example
  `crates/lr-shadow/examples/token_class.rs`
  (`cargo run -p lr-shadow --example token_class`); API snapshot
  regenerated.

### Rope input — §7.1's editor integration seam

- **incremental**: [`rope`] — §7.1's "ropey::Rope accepted as an
  alternative input for editor integrations — the incremental engine
  consumes rope deltas as edit descriptors (§7.7)". [`edit_between`]
  derives the engine's [`Edit`] descriptor from a rope state pair (an
  editor's transition): common character prefix and suffix, the middle
  span of the new rope as the replacement text — char-aligned by
  construction, so the text is always a valid `&str`; equal ropes
  decline with `None` (nothing to classify). [`apply_edit`] closes the
  §8 "ropey-compatible" loop the other way, applying a descriptor back
  onto a rope (byte offsets resolved to ropey's character indices once
  per boundary). The cover is conservative, never wrong: a multi-hunk
  rope change yields one wide replacement span whose splice still
  reconstructs the new text exactly, so the engine's fast-path
  predicates and fallback stay correct — the engine-on-descriptor
  stream is equivalence-gated against a fresh full lex and against the
  hand-built string edit (`tests/rope.rs`: insertion, deletion,
  replacement, multibyte, empty→document and back, round trip, engine
  equality, the multi-hunk cover). [`Rope`] is re-exported so consumers
  pin one ropey version through this crate (ADR-012's thin-wrapper
  posture). The incremental book chapter gains the "Rope input" section
  with the `rope_edit` recipe compiled by the docs gate; criterion
  suite `bench/benches/rope_edit.rs` (descriptor derivation + engine
  run vs the string edit); consumer example
  `crates/incremental/examples/rope_edit.rs`
  (`cargo run -p incremental --example rope_edit`); API snapshot
  regenerated.

### The balanced-block fast path — §7.7's second reparse accelerator

- **incremental**: [`Engine::incremental_edit_with_brackets`] — the
  §7.7 fast path 2 ("small balanced-brace block → re-parse block … fall
  through to the general engine on mismatch") at the token-stream
  engine's level: multi-token damage contained in a bracket-balanced
  block relexes ONLY the smallest enclosing block, with the margin
  window's predicate discipline carried over (exact tiling, error-free
  fragment, boundary kind AND text agreement, pair-table balance with
  interleaved pairs rejected). Every rejection falls through to the
  full relex — the method is a pure accelerator and [`Engine::
  incremental_edit`] is now its `&[]` form, so the public surface only
  grows. Resolves the issue 030 drift honestly: its Work section
  claimed the balanced-block reparse, but `incremental/src` only ever
  shipped the margin-window path (grep-evidenced); the plan line now
  has code, tests, and a bench. Measured (`bench/benches/
  incremental.rs`, run-fast): the block splice saves ~80× over the
  fallback on a 256-row document (33 µs vs 2.7 ms per edit).
  Seeded block-edit fuzz (200 deterministic multi-token edits) keeps
  the issue 030 equivalence gate: `reparse(edit(x)) == fresh_parse(x)`
  on every path.

### The cross-backend oracle — `syntact test-all`

- **lr-shadow**: [`driver`] — the table-driven LR(1) runtime (roadmap
  §7.4's "table-driven LR (O1 tier)" and §7.10's O1 row). Until this
  seam the shadow automaton was analysis-only: `codegen-rust`'s table
  emission (issue 015) had no runtime consumer, and §7.4's "cross-backend
  oracle" had no table backend to compare against. [`parse`] is a
  deterministic, total stack machine over the automaton's
  `action`/`goto` tables — shift/reduce/accept with the §7.4
  expected-set extraction on every rejection (state, offending feed
  index, sorted expected terminals), and a deterministic step budget
  (the §7.5 work-budget posture) that turns the ε-reduce/goto cycles a
  hand-built ε-cyclic table can contain into a rejection instead of a
  hang. Unit-tested over the kernel-worklist automaton: accept/reject,
  nullable-start ε derivations, reduce/goto loops, expected-set
  contents, determinism, the budget.
- **cli**: [`syntact test-all <GRAMMAR.gir> <FILES…>`]
  (crates/cli/src/testall.rs) — §7.4's differential oracle and §11.1
  #4's self-differential as a registry-free library seam plus command:
  both backends consume the SAME scanner feed (`Lowered::feed`), the
  descent verdict (a clean derivation, with the nullable-start clause
  the engine's silent zero-progress close requires) must equal the
  table verdict (the accept action) on every corpus document. A
  rejected run reports the table step error by token name; the whole
  evaluation runs twice (fresh loader → automaton → feeds) and the
  report refuses to claim determinism unless the second pass reproduces
  the first (ADR-013 byte-stable JSON via `--json`). Exit codes follow
  the command convention: 0 agreement, 1 disagreement (one backend
  mis-classifies the language), 2 usage/IO. Book chapter
  `docs/book/test-all.md` with the `test_all` recipe compiled by the
  docs gate; criterion suite `bench/benches/testall.rs` (descent vs
  table per fixture document); consumer example
  `crates/cli/examples/testall.rs`
  (`cargo run -p cli --example testall`); API snapshot regenerated.

### PGO superinstruction mining — the interpreter's fused token shifts

- **descent**: [`superinstr`] + [`parse_events_with`] — the O3 tier's
  "superinstruction fusion" for the descriptor interpreter (roadmap
  §7.10, §10.2, §12.2 "superinstruction mining", the data-driven
  synthesis of §1.3 #16). [`mine`] profiles the §5.2 `profile/` corpus
  idea into a [`SuperSet`] of hot adjacent token-shift pairs — only
  pairs observed ≥ `min_count` times enter the table ("only from PGO
  hot paths"), ordered count-descending with kind-ordered tie-breaks
  and capped (the mined table is a diff-stable, reviewable artifact);
  [`parse_events_with`] runs the engine with the table so every maximal
  `Pat::Tok` run whose adjacent pairs are hot executes as ONE fused
  dispatch, checks-and-consumes in a single feed lookup per token, and
  keeps the `Seq` committed-prefix discipline on mid-run mismatch. The
  fused output is conformance-gated to equal [`parse_events`]'s run
  byte for byte on valid AND malformed input (`crates/descent/tests/
  superinstr.rs`, the §10.2 "conformance-gated" criterion; the lowered
  JSON pipeline is in the gate). Measured honestly
  (`bench/benches/superinstr.rs`): on the JSON fixture the fused path
  lands ~5–7% behind the generic interpreter — below the §10.2 ≥10%
  ship gate, so the table stays an opt-in per-grammar,
  decision-by-measurement artifact (the ADR-010 pattern) and the
  default [`parse_events`] path is untouched; deeper fusion sites (the
  `Alt` dispatch, the Pratt atom) are the follow-up. Mining cost is
  bench-per-corpus (`superinstr/mine/*`). Consumer example
  `crates/descent/examples/superinstr.rs`
  (`cargo run -p descent --example superinstr`).

### The parallel query drive — issue 036's execution half

- **runtime-core**: [`parallel_query`] now scans its chunks on scoped
  worker threads instead of only planning for them, and
  [`parallel_query_with`] is the general form taking any scan predicate
  (the kind-set query shape) — issue 036's "parallel query mode over
  the SoA chunk plan with deterministic ordered merge", the same
  `std::thread::scope` drive the structural index's region-parallel
  validation runs on: workers own contiguous ascending chunk ranges,
  per-worker hit lists join in worker order, and the final
  ascending-start sort keeps the merge contract explicit — the merged
  output IS the sequential scan byte-for-byte at every fan-out
  (`0` = `available_parallelism`, any count capped at the chunk
  count), pinned by parity/determinism/exactly-once-scan tests over a
  50k-token seeded corpus (`crates/runtime-core/tests/
  parallel_query.rs`). Measured (`bench/benches/persistent_query.rs`):
  on the 50k-token corpus the scoped drive's spawn overhead dominates
  (sequential ~79µs vs w2 ~143µs in the bench build) — the contract
  delivered here is the parallel mode + deterministic merge; a
  persistent worker pool is the follow-up. Consumer example updated
  (`crates/runtime-core/examples/persistent_query.rs`).

### The PGO pipeline emission — the compiler pipeline's 13th pass

- **cli**: [`syntact pgo`](crates/cli/src/pgo.rs) — the pass-13
  obligation ("PGO wiring: instrument profile corpus, emit cargo pgo
  scripts, merge profiles", roadmap §6.1, ADR-014) as a
  registry-routed command: name a registered pack and its profile
  corpus (the §5.2 `profile/` idea) and get the complete
  instrument → train → merge → use → bench pipeline as two
  deterministic artifacts (`manifest.kdl`, `pgo.sh`). Training reuses
  the engine end-to-end (the instrumented `syntact` binary drives its
  `conformance` command over the corpus through the named pack), the
  bench phase exists only where `crates/bench` registers a suite for
  the pack, emission is byte-stable for identical inputs (ADR-013),
  and every invalid input is a named refusal — unknown packs (with the
  registered list), empty corpora, paths the emitted script could not
  carry. Library seam `cli::pgo` (`plan` pure, `emit` filesystem,
  `render_json` for `--json`); consumer example
  `crates/cli/examples/pgo_pipeline.rs`; book chapter
  `docs/book/pgo.md` with the `pgo_pipeline` recipe compiled by the
  docs gate; API snapshot regenerated.

### `syntact import` — the tree-sitter adoption wedge on the CLI

- **cli**: `syntact import <GRAMMAR.js> [-o <FILE>]` (roadmap §9.1
  command list, ADR-015) wires the importer library (issue 037) into
  the command line: the converted gir surface goes to stdout or disk,
  gated to load back through `gir-syntax` before anything is written
  (the wedge gate: an import nobody can load is worthless), with the
  mapped/dropped/why provenance log in text or `--json` form. Library
  seam `cli::import` (`import_document` with the reload gate,
  `render_json`); `importer` added to the workspace dependency table
  and the cli manifest; consumer example
  `crates/cli/examples/import_grammar.rs`; book chapter
  `docs/book/import.md` with the `import_grammar` recipe compiled by
  the docs gate; API snapshot regenerated.

### Persistent-red is loom-clean — the model-checked concurrency contract

- **runtime-core**: the persistent-red contract
  ([`RedHandle`], [`Version`], [`count_shared`]) is now model-checked,
  not prose-asserted (roadmap §11.2 "loom for the persistent-red
  mode", §12.3 P4 gate "persistent-red mode loom-clean"). A test-only
  `loom` cargo feature swaps the persistent module's version-cell
  `Arc` for loom's model type — the REAL handle participates in the
  interleaving search (tree internals stay on the kernel's `std` Arcs,
  which carry no concurrency of their own); `crates/runtime-core/
  tests/loom_red.rs` explores every schedule of a single writer
  publishing to two readers and of a reader retaining a version across
  three publishes, pinning: whole-version publication (readers never
  observe a half-published tree — a byte-sum walk proves every
  snapshot complete), cross-version structural sharing (the shared
  leaf `Arc` is pointer-identical, witnessed by `count_shared` on the
  retained history), version retention (strictly increasing numbers,
  the reader's snapshot alive after the writer exits — strong-count
  proven), and the single-writer/multi-reader shape. Run:
  `cargo test -p runtime-core --features loom`. The crate's own
  persistent unit tests run through a `run_model` shim (plain
  execution normally, loom's scheduler under the feature).

### Region-parallel chunk drive — the parallel half of the chunk seam

- **structural-index**: [`validate_chunks_parallel`] +
  [`validate_chunks_parallel_with`] + [`validate_plan_parallel`] — the
  chunk plan now executes on scoped worker threads instead of only
  planning for them (roadmap §7.9 "parallel chunk parsing", §12.2
  "region-parallel scanning", the execution half issue 032 left as the
  planning API). `std::thread::scope` fan-out, no `unsafe`, one fresh
  [`ChunkValidator`] per chunk via the factory seam (stateful checkers
  never see another chunk's bytes), workers capped at the chunk count
  with `0` resolving to `available_parallelism`, and the deterministic
  ordered merge: chunks are planned in scan order, workers own
  contiguous ascending ranges, and per-worker fault lists join in
  worker order — the merged [`ChunkReport`] IS the sequential
  [`validate_chunks`] verdict byte-for-byte, pinned by parity tests at
  every fan-out over clean + faulted + 64-seed corpus sources (with an
  engagement gate keeping the plans multi-chunk). Clipping semantics
  are shared with the sequential drive through one `chunk_text`
  helper, so the two drives cannot drift. Benchmarked
  sequential vs w1/w2/w4/w8/auto (`bench/benches/region_parallel.rs` —
  ~1.9× on the 8-chunk fixture, auto workers, debug build); consumer
  example `crates/structural-index/examples/region_parallel.rs`
  (`cargo run -p structural-index --example region_parallel`).

### Gated drives — the step-gated early-exit seam

- **runtime-core**: [`DriveGate`] + [`drive_sink_until`] — the strict
  driver contract `drive_sink`'s docs reserve their failure channel
  for: every step is shown to the gate before it reaches the sink, a
  `ControlFlow::Break` halts the drive with the rejected step
  undelivered, and the run returns a copyable [`DriveStats`]
  (`forwarded`, `stopped_early`) instead of nothing. The trait
  completes the stream-side gate family — [`FilterSink`] shapes what a
  sink receives, a gate decides whether the drive continues at all —
  mirroring the `ControlFlow` convention already on
  `structural_index::RegionSink` and `view::visit::Visitor`. Blanket
  impl for `FnMut(&FilterStep) -> ControlFlow<()>` closures;
  [`MaxErrors`] is the built-in error-budget gate (let the first `max`
  diagnostics through, halt on the one that exceeds). Pinned by
  parity/early-exit/budget/truncation-differential tests; benchmarked
  baseline vs pass-through vs early-stop
  (`bench/benches/drive_gate.rs`); consumer example
  `crates/runtime-core/examples/fail_fast.rs`
  (`cargo run -p runtime-core --example fail_fast`).

### Tree-level changed ranges (§7.7 downstream invalidation)

- **incremental**: [`tree_diff`] — the green-tree counterpart of the
  token-level `changed_ranges`: a parallel old/new walk classifies every
  compared subtree pair as `Matches`/`MayDiffer`/`Differs` (the
  tree-sitter `get_changed_ranges.c` shape) and reports the coalesced
  new-source byte ranges where the trees disagree. Identical prefix/
  suffix absorption keeps insertions and token edits precise; a refused
  middle keeps multi-edit reports conservative-sound. [`DiffVisitor`] is
  the observability seam (one event per comparison, `ControlFlow` early
  exit — the `RegionSink` convention); [`RangeCollector`] is the
  built-in consumer and `changed_tree_ranges` the convenience entry
  point. Pinned by hand-built unit suites, real JSON pack integration
  tests (token-precision, insertion, value reshape), structural
  invariants, and a 150-round seeded fuzz with a determinism re-run and
  a shape-isomorphic single-token precision gate. Benchmarked
  identical/edit/brute-force (`bench/benches/tree_diff.rs`); consumer
  example `crates/incremental/examples/tree_diff.rs`
  (`cargo run -p incremental --example tree_diff`).

### Sink statistics + predicate-gated filtering

- **runtime-core**: [`StatsSink`] — the per-kind statistics consumer:
  node/token histograms, max enter/exit depth, token byte coverage and
  the totals in one [`StreamStats`] snapshot (the O(kinds) composition
  counterpart of `ValidationSink`'s O(1) totals); grammar profiling and
  kind-coverage reports read off the snapshot instead of re-walking the
  tree. Pinned by fixed-stream, underflow, tee-parity and randomized
  oracle tests; benchmarked solo and zipped with `ValidationSink`
  (`bench/benches/stats_sink.rs`).
- **runtime-core**: [`FilterSink`] + [`FilterStep`] — the predicate-gated
  forwarding decorator: every step is shown to a
  `FnMut(&FilterStep) -> bool` gate and only accepted steps reach the
  inner sink — drop diagnostics by index or restrict a token pass to
  the kinds a tool cares about, without a second drive. Benchmarked
  pass-through vs token-dropping (`bench/benches/filter_sink.rs`).
- **runtime-core**: consumer example `examples/stats_sink.rs` — one
  drive over a hand-built stream: validation verdict plus per-kind
  statistics (run `cargo run -p runtime-core --example stats_sink`).
- **docs**: the §7.2 consumer table (module docs and roadmap) now lists
  the kind-statistics and step-gated rows alongside the shipped
  diagnostic-resolution row.

### Shared pack registry (issue 046)

- **pack-registry**: one canonical registration of the ten packs with
  three lookup axes (name, language id, extension/URI) and the uniform
  fn-pointer entry points; the CLI, both language servers, and the
  playground server consume the seam (the playground previously
  reached only seven packs).

### Streaming sinks — query matcher + region validator

- **runtime-core**: [`TeeSink`] — the two-way sink combinator that
  runs two consumers (tree builder + query matcher) over one
  `drive_sink` pass; consumer-table row for the streaming query
  matcher now points at a real implementation.
- **query**: [`QuerySink`] — the push-based query matcher implementing
  `runtime_core::sink::Sink`; matching, capture binding, dedup, and
  predicate dispatch share the pull cursor's evaluation path, pinned
  by a differential suite (valid, malformed, hand-packed, and 300
  seeded randomized streams) and a criterion head-to-head.
- **structural-index**: the region sink seam — [`RegionSink`] +
  `scan_regions` (ControlFlow early exit) with the index collector as
  a consumer, and [`FaultScanner`], the streaming fail-fast validator
  now behind `validate_fast`: the "without building the index"
  contract is real (dhat-gated at zero allocations) instead of
  documented-only.

### Chunked validation — the balanced-plan seam

- **structural-index**: `plan_chunks` now cuts chunks at TRUE depth-0
  boundaries. The region index records the depth at each region's end
  (braces do not split Code regions), so a region like ` } x` recorded
  depth 0 while the position it starts at actually sits at depth 1 —
  the old candidate filter picked such starts and produced unbalanced
  chunks (e.g. `{ "s" } x` split into `{ "s" ` + ` } x`), breaking the
  "each chunk is independently parseable" contract its own docs claim.
  Boundaries are now chosen by the depth the boundary sits at (the
  previous region's end depth), pinned by balance-property tests.
- **structural-index**: the chunk-validation seam consuming those
  plans — [`ChunkValidator`] (validate one chunk in isolation), the
  built-in [`ChunkFaultScanner`] (a fresh fail-fast FaultScanner per
  chunk), `validate_chunks` / `validate_chunks_with` /
  `validate_plan`, and the merged [`ChunkReport`] (faults attributed
  to their chunk, offsets rebased to source coordinates). Verdict
  parity with the whole-source `validate_fast` (clean ⇔ clean; first
  fault = whole-source fault) is pinned by differential + seeded
  property tests, a criterion head-to-head, and the
  `validate_chunks` consumer example. This is the shape the
  region-parallel roadmap (P4) runs on.

### Diagnostic resolution — the consumer-side error seam

- **runtime-core**: [`DiagCollector`] — the sink that resolves the
  event stream's deferred diag indexes through the parse's side table
  into owned, stream-ordered `Diagnostic`s (message + byte range),
  with an `unresolved` counter for out-of-table indexes. Every other
  shipped sink treats the error channel as a count at most; tree-and-
  diagnostics consumers now zip the collector into a `TeeSink` half
  and get both from one `drive_sink` pass. Pinned by unit tests, a
  property-oracle extension, a criterion bench group, and the
  `diag_collector` consumer example (runtime-core's first example).

### Documentation and debt

- Drift fixes: `drive_sink`'s error/tag docs, the persistent module's
  parallelism claims (the chunked merge is single-threaded today — the
  parallelism is caller-side), `TreeBuilder::finish`'s open-stack
  behavior, the incremental engine's `ContextHash` mention, the
  cookbook recipe list, the CLI usage string (missing `packs`), and
  the stale issue-044 pointer in the workspace lint rationale.
- Debt: the duplicated `#[cfg(test)]` banner in `lr-shadow`'s lower
  module removed; the vacuous u32-guard test in `runtime-core`'s input
  layer rewritten to assert what it actually verifies; gir-syntax's
  unused `thiserror` dependency dropped; the bare `unreachable!()` in
  codegen-rust's pattern emitter now states its narrowing invariant.
- Drift: the roadmap's "persistent red mode is a cargo feature of
  runtime-core" claim corrected (runtime-core defines no cargo
  features; the merge is single-threaded caller-side parallelism
  today) and §12.2's gantt annotated with the compressed actual
  delivery (issues 001–094 shipped 2026-11-02 → 2026-11-23);
  packs-json's `parse` doc no longer claims it returns the diagnostic
  side table (it returns the tree only).

### Compiler loop — descent-lower (issue 043)

- **descent-lower**: the grammar → descriptor compiler — the keystone
  that closes the pipeline's compiler loop. The front half always
  *analyzed* grammars and the runtime always *interpreted* descriptors,
  but nothing connected the two (every pack parser was hand-written).
  A canonical IR `Grammar` now lowers deterministically into the
  `descent::Desc` shape: one dense kind space (node rules, node tokens,
  plain tokens, trivia, unmatched sentinel), transparent-rule inlining
  (acyclicity-checked), FIRST/FOLLOW-driven LL(1) dispatch guards, and
  pratt-hinted rules lowered to `PrattDesc` tables whose operator nodes
  ride the operator token's kind. A trailing `rep(recover)` document
  sweep keeps arbitrary input byte-faithful. Every canonical form v0
  cannot express (lookahead predicates, bounded repetitions, transparent
  cycles, LL(1) conflicts, malformed pratt shapes) is a named refusal —
  nothing mis-lowers silently. `Lowered::feed` bridges the lexgen
  scanner to the engine's clean-feed contract.
- **fix(gir-syntax)**: the derived pratt right binding power followed
  the wrong encoding (`lbp - 1` for left-associativity); it now derives
  `rbp = lbp + 1` per the descent engine's documented `InfixDesc`
  contract. Latent until now — no consumer executed hints end-to-end
  before descent-lower.
- **fix(importer)**: `prec.left` hints emitted `rbp = lbp` (the
  right-associative encoding); converted grammars now carry
  `rbp = lbp + 1` for left associativity.
- **bench**: `benches/lowered_json.rs` — the generated pipeline
  head-to-head against the hand-written reference (scan / parse_events /
  green_tree per fixture, plus the one-time compile step), and
  `tests/lowered_budgets.rs` dhat gates (lower ≤ 600 blocks, generated
  parse ≤ 5× reference on the steady fixture — the engine's per-entry
  descriptor clones are the known follow-up).
- **lints**: every `#[allow]`/`#![allow]` moved out of crate sources
  into justified `[workspace.lints.clippy]` overrides — the source tree
  is now allow-free (`grep -rnE '#!?\[allow\(' crates/` is empty).
### Editor tooling — pack-lsp (issue 042)

- **lsp**: the pack language server (roadmap §12.2 p3d "LSP for
  packs") — a std-only LSP 3.17 server over stdio for the ten shipped
  pack languages. Documents resolve their pack by `languageId` then uri
  extension; one pack parse per version builds the green tree plus a
  parent-indexed outline from which every view is prebuilt: error-region
  diagnostics (push + pull), a hierarchical document outline named by
  first-significant tokens, folding ranges, shape-classified semantic
  tokens (fixed four-entry legend, delta-encoded), kind+text document
  highlight, and selection ranges. The stdio transport loop is
  generalized behind a `Handler` trait both servers implement. Served
  by `syntact pack-lsp`.
- **cli**: `pack-lsp` subcommand (`--max-message` bound, default 8 MiB).
- **bench**: `benches/pack_lsp.rs` (open/didChange/query latencies for
  json+toml+python fixtures) and `tests/pack_lsp_budgets.rs` dhat gates
  (open ≤ 450 blocks/KiB incl. the pack parse, zero-alloc no-match
  highlight and prebuilt-view reads).
- **perf**: the outline emits span-boundary events in document order, so
  one monotonic UTF-16 sweep (no sort) positions every view; document
  open and didChange dropped ~24% on the JSON fixture.

### Editor tooling — gir-lsp (issue 041)

- **lsp**: the `.gir` grammar language server — std-only JSON-RPC 2.0
  over stdio with LSP `Content-Length` framing: completion of
  rules/tokens/markers, hover on annotations and declarations, inline
  conflict squiggles (surface errors, LL(1) conflicts downgraded on
  pratt rules, LR(1) shadow conflicts via production origins,
  unreachable rules), definition/references, document symbols, and
  rename with stable-ID preservation (declaration order — and the
  dense `RuleId`/`TokenId` numbering — never moves). Incremental
  `didChange` sync with UTF-16 position mapping (binary-searched line
  index). Served by `syntact lsp`.
- **cli**: `lsp` subcommand (`--max-message` bound, default 8 MiB).
- **bench**: `benches/lsp.rs` (open/reanalysis/query latencies) and
  `tests/lsp_budgets.rs` dhat gates (zero-alloc definition lookup,
  per-item completion, per-decl symbols, per-site rename, open
  ≤ 600 KiB/KiB incl. the external loader bound).

### Phase 5 — ecosystem 1.0 (issues 037–040)

- **importer**: tree-sitter `grammar.js` → gir KDL converter with a
  deterministic mapped/dropped/why report, regex-decided literal
  merging, separated-list sugar detection, externals as flagged
  placeholder tokens, and the kind-multiset conformance wedge over five
  fixture grammars (json, toml, ini, csv, markdown).
- **playground-server**: std-only HTTP parse service (`POST /parse`,
  `GET /packs`) with a pure router, bounded request sizes (413),
  graceful shutdown, and deterministic JSON serialization over all
  seven packs.
- **docs**: the syntact book (six chapters) plus a cookbook of five
  recipes that are compiled and executed by the test suite; chapter
  code blocks are pinned to the recipes byte-for-byte and SUMMARY and
  chapter links are checked.
- **api freeze**: semver policy, the `docs/api-snapshot.md` public-item
  freeze enforced by `api_snapshot`, changelog; three community packs —
  **INI**, **CSV**, **Markdown** — shipped at the flagship bar
  (per-family shapes, losslessness, determinism, recovery budgets).
- **fix(gir-syntax)**: seq markers now wrap their own item when
  lowering to the IR (a marked item used to be wrapped onto the wrong
  element, and a one-item sequence with a marker failed to lower).

### Phase 4 — performance maxima (issues 033–036)

- **packs-rust / packs-c / packs-sql**: byte-based reference parsers
  with quote disambiguation, declarator grammar, and case-insensitive
  keywords.
- **runtime-core**: persistent-red mode + parallel queries.

### Phase 3 — incremental & queries (issues 030–032)

- **incremental**: the reparse engine (margin-window fast path,
  context hashes, fallback discipline) with incremental-equivalence
  fuzzing.
- **query**: the query compiler + streaming matcher (kind bitsets,
  quantifiers, predicates, captures).
- **structural-index**: block scanner + SoA region index.

### Phase 2 — recovery & flagship packs (issues 027–029)

- **packs-python**: fused scanner+parser with INDENT/DEDENT and
  f-strings.
- **packs-typescript**: byte-based TS-subset parser with ASI.
- **cli**: `syntact trace` — per-region recovery events with JSON and
  text output and rescan parity against the full scan.

### Phase 1 — analysis & codegen (issues 010–026)

- **gir-analysis**: FIRST/FOLLOW, LR(1) shadow automaton, the
  determinism report, expression lowering and factoring.
- **lexgen**: the lexer compiler (mode stacks, expected-mask PHF,
  single-token relex).
- **codegen-rust**: the compact-table backend (row displacement, diff-
  stable emission).
- **recovery**: the uniform-cost repair planner with sync hints and
  cost models.
- **harness**: the conformance runner, differential driver, recovery
  calibration, and criterion budgets.
- **packs**: JSON and TOML reference packs at the flagship TDD bar;
  `syntact check/build/conflicts/conformance/trace` CLI.

### Phase 0 — foundations (issues 001–009)

- Workspace scaffold, toolchain, ADR discipline, and the runtime-core
  event stream, green/red trees, token sets, and diagnostics.
