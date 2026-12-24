# Contributing to Palomar

## Where things are

Read [AGENTS.md](AGENTS.md) for repository rules, [docs/](docs/README.md) for the
behavior Palomar implements, and [docs/architecture.md](docs/architecture.md) for how
the code is organized. WebSocket transport and Git hooks are not set up yet.

## Reproducible setup and fast feedback

- Rust 1.94 is pinned in `rust-toolchain.toml`, including rustfmt and Clippy, and is
  the minimum supported Rust version (MSRV) in `Cargo.toml`. Advance these deliberately.
- Use Rust 2024. The workspace contains the root `palomar` server/library/binary and
  `crates/palomar-domain` for pure resource values, validation, and lifecycle rules.
  Keep dependencies directed from server to domain; do not add server/runtime/HTTP
  dependencies to the domain crate.
- Commit `Cargo.lock` and `ui/package-lock.json`. Node is pinned in `.node-version`
  to [24.22.1](https://nodejs.org/en/blog/release/v24.22.1/); npm 11.6.2 is declared
  in `ui/package.json`. Use `npm ci --prefix ui` for a frozen frontend install.
- Document clean-checkout setup, configuration defaults, and the shortest command
  that starts a usable emulator. Use port `4590` and the `PALOMAR_*` environment prefix.
- Use `/_palomar/*` for local control routes and SSE in code, examples, tests, and
  probes.
- Run `npm run dev --prefix ui` alongside `cargo run --locked` for hot reload.
  Vite proxies emulator controls/events to port 4590. Plain Rust checks need no
  frontend bundle. Use `sh scripts/build.sh` for a distribution with embedded UIs.
- Run `sh scripts/preflight.sh`; CI uses this same entry point. It requires Rust
  and a POSIX shell (Git Bash on Windows). With frontend dependencies installed,
  `PALOMAR_CHECK_UI=1 sh scripts/preflight.sh` also validates the UI and embedded build.
  Run browser checks separately with `npm run test:browser --prefix ui` after building
  the frontend and installing Chromium. They use local API fixtures, not a live server.

## Rust implementation standards

Use `unsafe_code = "forbid"` and Clippy `all` plus `pedantic`, with warnings treated
as errors during preflight. Every package inherits the workspace lint policy and
shared Rust edition/MSRV. Explain local lint allowances; avoid blanket suppressions.

Keep domain validation and state transitions synchronous where practical. HTTP
handlers parse, invoke domain operations, and map results to protocol responses.
Account adapters convert `Params` into owned `AccountName` / `CreateWaba` commands
before calling application orchestration. Follow this boundary when changing other
commands; transport parsing belongs in adapters, not the domain crate.
Represent closed sets and lifecycle states with enums; use resource ID newtypes
where they prevent mix-ups. Keep internals private and expose the smallest useful
API. Introduce traits at real substitution points, such as time and webhook transport.

Use typed errors with source context (for example, `thiserror`) and one mapping to
Graph error responses. Return expected failures through `Result`; production
`unwrap`/`expect` needs an explicit invariant justification. Test assertions may use
them. Preserve wire field names, timestamp types, and synchronous versus asynchronous
failure behavior. Document intentional compatibility limitations.

Do not hold locks across `.await` or perform blocking filesystem/crypto work on async
workers. Bound concurrency, queues, payload sizes, retained logs, retry attempts,
and outbound request duration. Handle slow WebSocket consumers explicitly. Own
background tasks, propagate cancellation, and drain or stop them on shutdown. Keep
persistence snapshots consistent and replace files atomically.

Use structured `tracing` diagnostics with request/delivery identifiers. Redact tokens
and secrets in logs, error contexts, and portal inspectors. Centralize configuration
resolution and test its documented precedence. Validate configuration at startup
with actionable errors.

## Validation

Run `sh scripts/preflight.sh`, `make check` for the UI-inclusive preflight, or use the
individual commands (`make` lists shortcuts for them):

```sh
cargo check --workspace
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --release
```

Run `cargo deny check` (requires cargo-deny) for advisories, licenses, and dependency sources;
prefer minimal dependency features and rustls, following Paloma. Review dependencies
for MSRV, maintenance, and actual need. Test supported operating systems and MSRV in
CI; exercise the release artifact with its embedded UIs.

Test promises, not internal function sequences. Cover malformed inputs, Graph errors,
exact webhook signing bytes, retry exhaustion, monotonic statuses, offline delivery,
reset isolation, and shutdown. Use local receivers and ephemeral ports; isolate files
and state per test. Inject a clock or use paused Tokio time for delays. Review golden
fixture changes against the intended API contract. After live wire changes, run
`sh scripts/update-protocol-fixtures.sh` and review the generated Rust/TypeScript
samples with both producers and validators; normal preflight detects fixture drift. Add regression tests for bugs and
focused integration coverage for new behavior. Browser checks should exercise both
the portal and simulator, including their live event connection.

## Development workflow

The Makefile wraps the common tasks; run `make` to list them.

```sh
make build         # Debug server with the UI embedded
make run           # Build and start it on port 4590 (ARGS="--persist state.json")
make test          # Rust and UI unit tests
make test-net      # Loopback network tests
make test-browser  # Playwright browser tests against the built UI
make lint          # Formatting, strict Clippy and UI types
make check         # The full CI preflight, including the UI
make release       # target/release/palomar with the UI embedded
```

The underlying commands:

```sh
sh scripts/preflight.sh
cargo test --test contracts
PALOMAR_CHECK_UI=1 sh scripts/preflight.sh
sh scripts/build.sh
```

For pull requests and pushes to `main`, CI first checks the complete Git diff.
Changes limited to `README.md`, `CONTRIBUTING.md`, `CHANGELOG.md`, `DESIGN.md`,
`AGENTS.md` and Markdown files under `docs/` skip the build, test and dependency
jobs. The lightweight **Change scope** and **CI result** jobs still run. Other
paths, mixed changes, unavailable history and manual runs use full validation.
Renames check both the old and new paths; pull requests compare against their
merge base and pushes include every pushed commit. Use **CI result** as the
required aggregate check if branch protection is enabled; it accepts intentional
documentation skips and fails if classification or required validation fails.
The SDK, Pywa and container workflows retain their own path filters.

Preflight checks formatting, compilation, strict Clippy, and tests. The configured
CI repeats it on Linux, macOS, and Windows using the current MSRV, Rust 1.94.
The macOS job uses one Apple Silicon runner: it validates ARM64 natively, then
cross-builds `x86_64-apple-darwin` and executes its tests through Rosetta using
[Cargo's target runner](https://doc.rust-lang.org/cargo/reference/config.html#targettriplerunner).
Both passes run the full preflight, release build, and real loopback transport tests.
The release binaries are checked with `lipo` and `--version` to verify their
architecture and execution. Test debug symbols are disabled to keep both target
trees within hosted runner disk limits.

For the Intel pass locally, use an Apple Silicon Mac with Rosetta already installed:

```sh
rustup target add --toolchain 1.94 x86_64-apple-darwin
sh scripts/preflight-macos-rosetta.sh
```

CI installs Rosetta on its disposable runner if missing; the local validation script
reports a missing installation without changing the machine. Native host build tools
remain ARM64; the tested executable code is x86-64.

`PALOMAR_CHECK_UI=1` also checks frontend formatting, TypeScript, unit tests,
the production bundle, and Rust with embedded assets; run `npm ci --prefix ui` first.
`scripts/build.sh` performs a frozen frontend install and builds the distribution
binary at `target/release/palomar` with its UIs embedded.

For hot reload, run `cargo run --locked` in one terminal and
`npm run dev --prefix ui` in another. Vite serves `http://127.0.0.1:5173/portal` and
proxies `/_palomar/*`, `/_media/*`, and versioned Graph routes to the API on port 4590. Branding and bundled fonts are copied from canonical
`assets/` files before frontend builds and dev startup.

Browser checks exercise the built UI against intercepted local API fixtures, without
an external service or running Rust server. Install Chromium once, then run:

```sh
npx --prefix ui playwright install chromium
npm run build --prefix ui
npm run test:browser --prefix ui
```

Recorder browser checks generate real encoded audio from an oscillator with a silent
AudioContext sink. They require no physical microphone or host audio output device.

These cover portal data, simulator filtering, mobile overflow, and the approved-template
send form, media-ID sending, on-demand attachment previews, session creation, runtime settings/fault forms, inbound locations, interactive selection, quoted replies, and reaction removal. Form tests use
stable snapshot fixtures; Rust's in-process stream tests
separately cover the real SSE protocol. Browser checks require an environment that
permits launching Chromium. Set `PALOMAR_BROWSER_PATH` to an existing compatible
Chromium executable when the bundled browser is unavailable.

`cargo test --test http_transport -- --ignored` exercises the production HTTP client
against an ephemeral loopback receiver. It requires local socket permission and runs
explicitly in CI. The normal suite uses injected HTTP receivers and paused timers
for deterministic callback, retry, and cancellation tests.

Supply-chain checks run separately in CI; locally, install `cargo-deny` and run
`PALOMAR_CHECK_DEPS=1 sh scripts/preflight.sh` to include them. Keep `Cargo.lock`
committed.

Regenerate the README screenshots with `make screenshots` after visible UI changes.

## Release validation

Run `sh scripts/verify-release.sh` in a normal developer terminal with Docker and
`cargo-deny` installed. It runs UI/dependency preflight, browser tests, real HTTP
transport tests, embedded and container builds, and expanded container smoke checks.
Review `ui/playwright-report/` and its screenshots before merging a release PR.

## Releases

release-plz keeps a release PR open on a `release-plz-*` branch with the next version and
its `CHANGELOG.md` entries. Its own commit has no sign-off, so squash-merge it with a
signed-off message:

```bash
gh pr merge <N> --squash --subject "chore(release): vX.Y.Z" \
  --body "Signed-off-by: Your Name <you@example.com>"
```

The merge tags `vX.Y.Z`, which builds `palomar` with the UI embedded for Linux, macOS
and Windows and attaches the archives and SHA-256 checksums to the GitHub Release. Run
the Release workflow by hand to build the same archives without publishing anything.

Successful tagged releases also publish versioned multi-platform Docker Hub/GHCR images and
open a Homebrew tap update PR. See [Release distribution](docs/distribution.md)
for one-time credentials, tap initialization, package visibility and publishing dry runs.

## Review and change management

Use `<type>/<short-kebab>` branches and Conventional Commit subjects of at most
72 characters. Use meaningful scopes such as `engine`, `graph`, `webhook`, `ui`,
`deps`, or `ci`. Sign off and sign commits with `git commit -s -S`; configure a
signing identity before committing. Describe changes and rationale in commits and
PRs, without AI attribution.

PRs need a concrete problem, resulting behavior, validation commands/results, and
screenshots for UI changes. Link issues or design milestones where relevant.
Document configuration, wire-format, and persistence compatibility changes and any
migration path. Mark breaking changes with `!` or a `BREAKING CHANGE:` footer.
Keep docs and behavior in the same change: the README for what users see first, and
the matching page under `docs/` for the details.

Versions and `CHANGELOG.md` are generated by [release-plz](https://release-plz.dev)
from commit subjects, so the commit type decides the next version and where the change
appears in the changelog. Do not edit the version or the changelog by hand.

## Client compatibility

Run `cargo test --locked --test client_compatibility` for captured Paloma producer
contracts. UI-enabled preflight also checks the Node harness safety rules. Refresh fixtures with a real client binary and review producer/version
changes; do not synthesize third-party request bodies to make tests pass.

`PALOMAR_PALOMA_BIN=/path/to/paloma sh scripts/verify-release.sh` opts into request
drift and live client checks. Normal release checks explicitly report when that
optional client gate is not requested. A live pass requires real loopback sockets;
fixture replay alone is not client transport validation.

`sh scripts/verify-pywa.sh` runs the pinned Pywa SDK over loopback HTTP and needs
Python 3.10+ and package-index access; the release script always runs it. Run it after
changing Graph envelopes or webhook payloads: SDKs that follow Meta's current wire
format (such as BSUID fields) catch gaps that Palomar's own fixtures cannot.

## Messaging changes

Commit domain changes and live events through `AppState::mutate`; lock the event bus
before the database. Do not publish a state transition separately from its state
mutation. Delayed work belongs in the engine's bounded `TaskTracker` and must observe
the generation cancellation token, so old work cannot alter state after reset.
Inject `Clock` through `AppState::with_clock` for wall timestamps and service-window
tests; advance paused Tokio time for delivery delays.

`tests/fixtures/inbound-text-body.json` and its companion signature are an independent
UTF-8/HMAC fixture generated using Python's `json` and `hmac` modules with the test
key `fixture-secret`. Preserve the body bytes when reviewing signature changes.
Inject `WebhookTransport` through `AppState::with_services` when testing callback
verification, routing, retries, and cancellation. The production reqwest adapter
never follows redirects and bounds verification response bytes. Do not put raw
callback URLs, verification tokens, or response bodies into error diagnostics.
Run `cargo test --test http_transport -- --ignored` where loopback sockets are
permitted; CI runs this production HTTP transport check explicitly.

## Media changes

Keep file bytes in `media::Store`, separate from serializable `Db` metadata. Acquire
locks in event bus → database → blob-store order, with no awaits inside lock scopes.
Reset clears metadata and blobs together. Hold an upload permit through body reading,
tracked blocking parse/hash work, and commit; verify the generation token at commit.
Preserve exact bytes and keep auth fields out of retained file backing buffers.

`multipart::decode` is the replacement seam for a maintained multipart library.
Preserve the negative and truncation contracts when changing it. The browser upload
fixture was generated with Node's native `FormData`, `File`, and `Request`; its PNG
prefix tests binary transport, not image decoding. Run `cargo test --test media`
for URL expiry, auth precedence, storage budgets, cancellation, and round trips.

## Phone and contact changes

Keep lifecycle commands in `phone`, block transitions in `contacts`, and QR records
in `qr`; Graph modules validate transport parameters and serialize wire envelopes.
Never derive PIN-bearing public state directly from private fields: `ManagedPhone`
serializes only its redacted view, and events use `PhoneView`. Profile patches must
validate completely before mutation. Keep all list and record counts bounded.

Block checks belong in both new-send validation and delayed status evaluation.
Suppressed inbound messages must not capture a webhook or refresh the service window.
Use paused time for pending-message behavior and an injected clock for verification
expiry. Preserve Paloma's detail/profile field sets and block-list body shapes in
`tests/phones.rs` and `tests/contacts.rs`. QR preview URLs must stay local and must
never send messages automatically or fabricate working image URLs.

## Template changes

Keep typed component validation in `template_components`, state/review transitions
in `templates`, and Graph parameter/filter/paging handling in `graph/templates`.
Validate complete component arrays before acquiring state locks or replacing data.
Each edit increments the internal revision; review jobs must check both revision
and generation under the mutation lock. Keep review work bounded and tracked.

Webhook routing must use the capture's field, not assume `messages`. Template status
captures are WABA-scoped and must not inherit phone overrides. Preserve the original
message HMAC fixture when changing shared envelopes. The template approval fixture
was generated independently using Python `json` (sorted keys, compact UTF-8) and
`hmac` with the default emulator secret. Run `cargo test --test templates` for CRUD,
paging, cancellation, review races, field subscriptions, and signature contracts.

## Template message changes

Resolve template names, exact languages, approval, and parameters inside the same
mutation that accepts a message. Store a rendered instance rather than looking up
the live definition during delivery or UI rendering. Use `MessageContent` and
`MessageType` to distinguish free-form text and templates; keep the existing text
wire shape and signed status contracts stable. Match faults by message type.

Keep template send decoding/rendering in `template_send`. Parameters are literal,
never recursively expanded. Bound both input values and rendered output. Template
sends bypass window checks without updating the inbound service window. Test SDK
request shapes, failed validation without side effects, frozen instances, offline
delivery, and cancellation in `tests/template_messages.rs`. The portal sender and
simulator must render content as text, never HTML.

## Media message changes

Keep uploaded-ID resolution and send-option validation in `media_send`; resolve under
the same mutation lock that accepts a message. Store attachment metadata in
`MessageContent`, never blob copies or signed URLs. Media sends remain free-form
for service-window checks, and faults match their exact `MessageType`. A deleted
file invalidates future sends/downloads without rewriting accepted message history.

Use `tests/media_messages.rs` for MIME families, ownership, captions/filenames, SDK
form envelopes, offline delivery, deletion, and lifecycle contracts. Simulator
previews must use authenticated same-origin fetches, load only on demand, and release
object URLs/requests when replaced or unmounted. Keep a single active preview across
all simulated phones. Never embed access tokens in URLs or render document HTML.

## Account ownership and UI boundaries

Keep account commands/validation in `src/accounts/`, HTTP adapters in
`src/control/accounts.rs`, and Graph edges in `src/graph/`. Root seed IDs are
compatibility aliases; resolve actual owners from resources. Template keys are
`(waba_id, name, language)`; subscription keys are `(app_id, waba_id)`. Validate
owner/child relationships atomically, revalidate after callback verification, and
preserve instance-wide budgets (16 businesses, 64 WABAs). Business deletion must reject the seed
and any owner with WABAs/catalogs. Never cascade or silently move resources. Business
SSE events update the normalized owner map; checkpoint v2 already represents it.
Local control endpoints are admin tools, not tenant
permission boundaries. Use `tests/wabas.rs` for isolation contracts and
`tests/persistence.rs` with `tests/fixtures/` for migration/restart behavior.

UI composition and React Router routes belong in `ui/src/app/`; feature components
and tests in `features/`; shared primitives in `components/ui/`; normalized state,
reducers, drafts, and account selectors in `state/`; wire types/validators and HTTP
helpers in `lib/`. Use `accountSnapshot`/`accountModel` for view scoping. Keep one SSE
provider above routed pages and account identity in URLs. Key view state by owner,
abort unmounted reads, release attachment URLs, and prevent stale responses from
clearing newer drafts. Instance controls must say they affect every WABA.

Styles are split into `ui/src/styles/` and imported by `style.css`. Serve assets
locally; bundled fonts live in `assets/fonts/` with `OFL.txt` and are copied into the
ignored `ui/public/` by `ui/scripts/sync-assets.mjs`. Reference HTML is
visual guidance only. Add browser scenarios under `ui/browser/`; run
`npm run test:browser --prefix ui` after building. Report blocked browser execution
separately from successful unit/build checks.

## Scoped credential changes

Keep authorization in `src/credentials.rs` and invoke it at every HTTP entry point:
Graph dispatch, individual QR routes, multipart upload (before/after buffering), and
signed media download. Resolve access from server ownership; deny shared admin nodes.
Reserve the issued prefix even in lenient mode so revocation cannot fall back to admin.
Only strict mode enforces access limits against callers choosing arbitrary tokens.
Keep token hashes/metadata private and bounded; never serialize secrets or put them
in Debug, SSE, diagnostics, or checkpoints. Reset/restore revoke credentials; WABA
removal revokes its tokens. Recheck authorization after body awaits and never hold
credential locks across awaits. Test mode/permission matrices and all entry points in
`tests/credentials.rs`; retain independent child-reference validation.

## Domain workspace boundaries

`crates/palomar-domain/src/` owns account/session values, identity validation, phone
lifecycle commands, template definitions/components, and message state transitions.
Use transport-independent validation, resource and calendar dependencies here;
serde_json is test-only. Keep HTTP clients, async runtimes, application state and
network/filesystem adapters in the root package. Validate dependency changes with
`cargo deny check` and preserve the pinned MSRV. Run
`cargo test -p palomar-domain` for fast synchronous checks without building the
server/frontend. Prefer immutable reads and validated commands; managed phone state
is private, so adapters cannot assign registration/verification/profile fields directly.

The root `palomar` package owns HTTP parsing, configuration, runtime aggregates,
locking, cancellation, task scheduling, private stores, persistence, webhook envelopes,
and UI embedding. Supply time and validated commands to the domain, then commit
results and publish events under the existing mutation lock. Map `ValidationError`
to the established Graph error envelope in the application adapter. Domain failures
must not acquire transport status codes or reference AppState.

Keep small compatibility facades while extracting consumers incrementally. Do not
move runtime aggregates into the domain solely to relocate files: Db and retained
messages still include server scheduling/subscription concerns. Do not expose
`AppState.inner` publicly or introduce reverse dependencies.
