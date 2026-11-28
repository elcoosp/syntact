# Contributing to syntact

Thanks for looking at the tree. This document is the governance tail of
the [architecture and roadmap](docs/architecture-and-roadmap.md) (§12.3
P5: "1.0 API freeze with semver policy; docs/book complete") — the gates
a change must pass and the conventions the repo reviews against.

## The gates a change must pass

CI ([.github/workflows/ci.yml](.github/workflows/ci.yml)) runs the same
checks you should run locally before opening a PR:

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo doc --workspace --no-deps   # with RUSTDOCFLAGS="-D warnings"
```

- **Formatting**: `cargo fmt` decides; no manual overrides.
- **Clippy**: pedantic is enabled workspace-wide in
  `[workspace.lints.clippy]` (root `Cargo.toml`) with a small set of
  targeted, *rationale-commented* relaxations. New relaxations need a
  comment justifying them like the existing ones.
- **`unsafe` is forbidden** workspace-wide (`unsafe_code = "forbid"`);
  the public API promise is safe Rust only. `missing_docs` is denied:
  every public item carries rustdoc.
- **The API snapshot is frozen** ([docs/api-snapshot.md](docs/api-snapshot.md)):
  `crates/cli/tests/api_snapshot.rs` fails on any added, removed, or
  retyped `pub` item. If your change intentionally moves the public
  surface, regenerate consciously with
  `SYNTACT_REGEN_SNAPSHOT=1 cargo test -p cli --test api_snapshot` and
  put the diff in your PR — the snapshot diff IS the API review.
- **Docs cannot rot**: every cookbook recipe in `docs/cookbook/recipes/`
  is `include!`d and executed by `crates/cli/tests/docs_sync.rs`, which
  also checks that every code block in the book matches a recipe. If you
  touch behavior the book describes, the book compiles against the new
  behavior or CI fails.
- **Changelog**: user-visible changes get a `CHANGELOG.md` entry under
  `[Unreleased]` in the established voice (what landed, which plan
  section it closes, where the tests/benches/examples live).
- **Performance**: benches live in `crates/bench` (criterion suites +
  dhat allocation-budget tests) and run under `cargo test --workspace`.
  Roadmap §10.2: no optimization without a measured win and a report.

## Conventions reviewers check

- **Plan fidelity**: work should trace to a plan line — the roadmap's
  §12.2 status note or an issue in `issues/done/`. PRs that close a
  named gap say which gap (file path + section) and prove it was open
  (grep/path evidence).
- **Exit codes**: CLI commands return 0 for ok, 1 for a negative
  verdict, 2 for usage or IO errors; every command supports `--json`.
  Refusals are named (the compiler never silently skips work).
- **Error style**: `Result<_, String>` message strings at the seams
  (the pack-registry `ParseFn` shape), diagnostics with spans below it.
- **TDD**: features land with their failing-test-first evidence — the
  first test pins the plan line the feature closes (see the per-feature
  test files under `crates/*/tests/` for the established shape).
- **One canonical registration**: the ten packs register once, in
  `crates/pack-registry`; the CLI, both language servers, the
  playground server, and the registry-driven commands consume that
  roster — never a private list.

## Versioning and releases

The workspace is versioned 1.1.0 with the public API frozen; the semver
promise is [docs/semver-policy.md](docs/semver-policy.md). Releases are
cut by the release workflow from `v*` tags with a git-cliff changelog.
The crates are not published on crates.io yet — use the git
dependencies shown in the [README quickstart](README.md#quickstart).

## Reporting vulnerabilities

See [SECURITY.md](SECURITY.md).
