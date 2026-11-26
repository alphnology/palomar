# Architecture

Palomar is one Rust binary that serves the emulated Graph API, the local control API,
a live event stream and the embedded React UIs from a single Axum router.

## Rust workspace

Palomar uses two packages, with one distributable binary:

```text
Cargo.toml                    # Workspace policy and root palomar application package
crates/palomar-domain/src/    # Resource values, validation, synchronous lifecycle rules
src/                          # Server/runtime, Graph/control adapters, jobs, persistence
ui/                           # React portal and simulator
```

The server depends on `palomar-domain`; the domain has no HTTP, Tokio, filesystem,
application-state, or UI dependency. Phone transitions take explicit time and preserve
private state behind commands. Domain validation maps to Graph errors and wire
contracts in the server. Use `cargo test -p palomar-domain` for isolated domain
feedback and the workspace preflight for full integration checks.

## Request path

A Graph call goes through these layers:

1. `request_policy`: browser host and origin isolation (see
   [Local browser access](configuration.md#local-browser-access)).
2. `params`: one bounded parse of the query, JSON, form or `multipart` body, with
   token precedence.
3. `graph/*`: resource handlers (`messages`, `media`, `templates`, `flows`, `phone`,
   `subscriptions`, `blocks`, `qr`, `automation`, `nodes`). They call domain validation
   and then the engine.
4. `engine`: commits state and live events together and schedules bounded, cancellable
   lifecycle tasks (`sent`, `delivered`, `read`, template review).
5. `webhook` and `delivery`: build the envelope, capture the exact signed bytes, and
   deliver with bounded retries to the callback chosen by `subscriptions`.

Control routes (`control/*`, `/_palomar/*`) drive the simulated user side through the
same engine, so a simulator reply and an SDK call produce the same state changes and
webhooks.

## Module map

| Area | Modules |
|---|---|
| Startup and wiring | `main`, `lib`, `config`, `clock` |
| State and events | `state`, `model`, `engine`, `events`, `live` |
| Graph and errors | `graph/*`, `params`, `multipart`, `errors` |
| Messages | `rich_messages`, `interactive`, `reactions`, `activity`, `sessions`, `users` |
| Media | `media`, `media_send`, `media_links`, `uploads` |
| Templates and Flows | `templates`, `template_send`, `template_components`, `flows`, `flows/*` |
| Webhooks | `webhook`, `delivery`, `subscriptions`, `webhook_console`, `transport` |
| Accounts and numbers | `accounts/*`, `business_numbers`, `phone`, `contacts`, `qr` |
| Local controls | `control`, `control/*`, `settings`, `faults`, `http_faults`, `credentials` |
| Persistence and UI | `persistence`, `persistence/*`, `ui`, `request_policy` |

Each module starts with a `//!` comment that states the invariant it keeps. Read those
first; [CONTRIBUTING.md](../CONTRIBUTING.md) has the engineering rules.
