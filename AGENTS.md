# Repository Guidelines

## Project Structure & Module Organization

Palomar is a local WhatsApp Cloud API emulator with a Rust server and embedded React UI shells. [README.md](README.md) is the landing page; [docs/](docs/README.md) tracks implemented behavior. [CONTRIBUTING.md](CONTRIBUTING.md) defines engineering standards adapted from Paloma.

Use the layout: `src/` for server/domain modules, `src/graph/` for resource handlers, `ui/` for portal/simulator, `assets/` for branding and screenshots, `docs/` for user documentation, and `tests/` for integration contracts. Keep `main.rs` thin; expose testable application assembly through `lib.rs`. Extract crates when dependency boundaries justify them.

## Build, Test, and Development Commands

Run `sh scripts/preflight.sh` (or `make check`, which adds the UI checks) for the same formatting, compile, lint, and test checks configured in CI. `make` lists the other build and test targets. Individual commands:

```sh
cargo check --workspace                         # Fast feedback
cargo fmt --all --check                         # Formatting
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace                          # Unit/integration tests
cargo build --release                          # Distribution binary
cargo run -- --help                             # Runtime options
```

Rust 1.94 is pinned and is the MSRV. Commit `Cargo.lock`; run `cargo deny check` for dependency changes (requires cargo-deny). Node is pinned in `.node-version`; use `npm ci --prefix ui`. Run `PALOMAR_CHECK_UI=1 sh scripts/preflight.sh` for full UI/embedded checks and `sh scripts/build.sh` for distribution. Use Prettier and strict TypeScript for UI code.

## Coding Style & Architecture

Use Rust 2024, rustfmt, `snake_case` functions/modules, and `PascalCase` types. Forbid unsafe code; enable Clippy `all` and `pedantic`; justify local exceptions. Use typed errors and `Result`; avoid production `unwrap`/`expect`. Explain module constraints with `//!` docs.

Keep domain transitions independent of HTTP and UI. Centralize Graph errors, configuration precedence, validation, webhook envelopes/signing, and status transitions. Prefer enums over boolean combinations and explicit dependencies over globals. Never hold locks across `.await`; bound queues, payloads, retries, and network timeouts. Track background tasks and shut down gracefully. Redact credentials from diagnostics.

## Testing Guidelines

Place unit tests beside code and integration tests under `tests/`; name tests after observable behavior. Verify exact Graph/webhook contracts, status ordering, offline delivery, signatures, and failure paths. Use local receivers, temporary state, deterministic IDs, and controlled time; avoid external services and timing sleeps. Add SDK compatibility and Playwright smoke tests as features land. No coverage threshold is configured.

## Commit & Pull Request Guidelines

Adopt Paloma's Conventional Commits: `feat(webhook): add retries`, imperative subjects within 72 characters, and `<type>/<short-kebab>` branches. Sign off and sign commits (`git commit -s -S`). Keep PRs focused; include rationale, relevant issues, reproducible validation, and UI screenshots. Update behavior documentation with code; mark breaking changes.

## Private Workspace Layout

Keep Meta documentation and supporting source resources in `local/meta/`. Put
temporary logs, reports, screenshots, caches and environments under `local/tmp/`,
using its named subdirectories. Keep runtime checkpoints and adjacent media in
`local/state/`; keep durable plans, reviews and backlog entries in their existing
directories. Read `local/README.md` when present for the full layout. Never commit `local/`.
