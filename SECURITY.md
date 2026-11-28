# Security Policy

## Supported versions

The workspace tracks `main`; security fixes land on the latest commit
and are cut into the next tagged release. The crates are distributed as
git dependencies (not yet on crates.io) — pin a `v*` tag or a commit to
consume a fixed version.

## Reporting a vulnerability

Do **not** open a public issue for a security report. Use GitHub's
private vulnerability reporting on this repository (Security → Report a
vulnerability), or contact the maintainers through the contact method
listed on the repository profile. Include: the affected crate(s), the
reproducible case (input + command), and your assessment of impact.

You will get an acknowledgment within 5 business days and a fix-or
-mitigation timeline within 30 days for accepted reports. Credit in the
release notes is opt-in.

## What the attack surface is

- **`runtime-core` and every pack**: safe Rust only — the workspace
  sets `unsafe_code = "forbid"` (see `[workspace.lints.rust]`), so the
  safety story is compiler-checked, not review-checked. The §11.1
  invariants (losslessness `render(parse(x)) == x`, parse determinism,
  recovery termination) are gated per pack by `syntact conformance`,
  the harness tests, and the deterministic fuzz CLI
  (`syntact fuzz`, roadmap §11.1.5) — malformed input never fails
  structurally, it produces `ERROR` nodes.
- **Recursion / stack depth**: the JSON pack bounds container nesting
  (`packs/json/src/reference.rs`, `MAX_DEPTH`); deep-nesting bombs are
  rejected into error regions, not the native stack.
- **The language servers**: `syntact lsp` / `syntact pack-lsp` run over
  stdio with a per-message size bound (`--max-message`, default 8 MiB);
  the pack LSP is std-only (no external I/O).
- **The playground server** (`crates/playground-server`): a bounded
  request-size accept loop; the router is a pure function over the
  shared pack registry.

## Scope notes

- The generated parser crates (`syntact build -o <DIR>`) are emitted
  safe-Rust code that depends on the same runtime surface; emissions
  are gated by the codegen tests (`crates/codegen-rust/tests/`).
- `docs/semver-policy.md` governs what counts as a breaking change to
  the frozen API ([docs/api-snapshot.md](docs/api-snapshot.md)).
