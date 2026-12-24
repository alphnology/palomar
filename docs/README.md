# Palomar documentation

Full documentation for **Palomar**, a local emulator of Meta's WhatsApp Cloud API for
development and tests. *Where your messages land.*

New here? Start with [Getting started](getting-started.md).

## Guides

| Doc | What it covers |
|-----|----------------|
| [Installation](installation.md) | Homebrew, release binaries, and macOS/Linux/Windows install scripts |
| [Getting started](getting-started.md) | Run Palomar, the first message round trip, the message lifecycle and its limits |
| [Configuration](configuration.md) | Flags and environment variables, auth modes, browser access rules, scoped credentials, persistence |
| [Portal and simulator](simulator.md) | Themes, one user's chat link, loading a large instance |
| [Testing](testing.md) | Fault injection, runtime settings, client compatibility with Paloma and Pywa |
| [Reproduction bundles](reproduction-bundles.md) | Portable synthetic state/media fixtures, sharing policy and atomic restore |
| [Containers](containers.md) | The container image, probes, persistence in a container, distribution builds |
| [Release distribution](distribution.md) | Docker Hub/GHCR publishing, Homebrew tap setup, version tags and dry runs |

## Reference

| Doc | What it covers |
|-----|----------------|
| [Platform scope](platform-scope.md) | Current platform/provider boundaries, parity gates and source conflicts |
| [API coverage](api-coverage.md) | Every Graph and control route Palomar implements |
| [Messaging](messaging.md) | Structured messages, buttons and lists, CTA URLs, location requests, replies, reactions, business-scoped user IDs |
| [Media](media.md) | Media library, sending by ID or link, resumable uploads, upload authentication |
| [Templates](templates.md) | Template management and review, sending templates with parameters, headers and buttons |
| [Flows](flows.md) | Flow management, assets, static and endpoint Flows, encryption, the simulator's Flow runner |
| [Webhooks](webhooks.md) | Callbacks and verification, signing, retries, the journal, synthetic test events, the live event stream |
| [Accounts](accounts.md) | Businesses, WABAs, simulated users, business numbers and their lifecycle, profiles, automation, blocking, QR codes |
| [Signup event fixtures](signup-events.md) | Local previews of Embedded Signup finish, cancel and reported-error session info; native OAuth integration status |

## Project

| Doc | What it covers |
|-----|----------------|
| [Architecture](architecture.md) | The workspace, the request path and a module map |
| [Contributing](../CONTRIBUTING.md) | Engineering standards, development workflow, validation and release checks |
| [Agent skill](../skills/palomar/SKILL.md) | Teach a coding agent to drive Palomar |
