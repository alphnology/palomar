<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/palomar-wordmark-dark.svg">
  <img alt="Palomar" src="assets/palomar-wordmark.svg" width="400">
</picture>

**Where your messages land.**

### A local WhatsApp Cloud API for development and tests

Run your WhatsApp bot end to end on your laptop or in CI: the real Graph API shape,
signed webhooks, and simulated users who reply, read and go offline. No Meta account,
no phone, no tunnel.

[![CI](https://github.com/alphnology/palomar/actions/workflows/ci.yml/badge.svg)](https://github.com/alphnology/palomar/actions/workflows/ci.yml)
[![GitHub release](https://img.shields.io/github/v/release/alphnology/palomar)](https://github.com/alphnology/palomar/releases/latest)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Built with Rust](https://img.shields.io/badge/built%20with-Rust-orange)](https://www.rust-lang.org/)

[**Quick start**](#quick-start) · [**Tour**](#a-30-second-tour) · [**Use cases**](#what-can-you-test) · [**Tests**](#use-it-in-tests) · [**AI agents**](#use-it-from-an-ai-agent) · [**Docs**](#documentation)

*One binary · portal and phone simulator built in · Meta's error codes · reset in one call*

</div>

---

```console
$ curl -H 'Authorization: Bearer EMULATOR_TOKEN' -H 'Content-Type: application/json' \
    http://127.0.0.1:4590/v26.0/1000000000000201/messages \
    -d '{"messaging_product":"whatsapp","to":"15551230001","type":"text","text":{"body":"Your order shipped"}}'
{"contacts":[{"input":"15551230001","wa_id":"15551230001"}],"messages":[{"id":"wamid.palomar.0000000000000001"}],"messaging_product":"whatsapp"}
```

Testing a WhatsApp integration against Meta means a developer app, a test number, a
real phone, and a public HTTPS endpoint with a valid certificate before a single webhook
reaches your code. Then the interesting cases, such as a user who is offline, a send that
fails with `131049`, or a template that gets rejected, are nearly impossible to trigger on
demand. Palomar answers the same Graph API calls on `127.0.0.1`, delivers signed
webhooks to `localhost`, and lets you script the user's side of the conversation.

> Palomar is an **emulator**. It never contacts Meta and never sends a real WhatsApp
> message. To work with the real Cloud API from your terminal, see its companion,
> [Paloma](https://github.com/alphnology/paloma).

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/screenshots/simulator-dark.png">
  <img alt="The Palomar user simulator: two simulated users chatting with a business, with reply buttons and read receipts" src="assets/screenshots/simulator-light.png">
</picture>

## Quick start

**1. Install and run.** Choose one of the following. Release builds include the API,
developer portal and phone simulator.

**Homebrew (macOS and Linux)**

```sh
brew install alphnology/tap/palomar
palomar
```

**Install script (macOS and Linux)**

```sh
curl -fsSL https://raw.githubusercontent.com/alphnology/palomar/main/scripts/install.sh | sh
```

**Install script (Windows PowerShell)**

```powershell
& ([scriptblock]::Create((Invoke-RestMethod https://raw.githubusercontent.com/alphnology/palomar/main/scripts/install.ps1)))
```

The scripts verify release checksums and install for your user. Add the printed
installation directory to `PATH`, then run `palomar --version`. For a pinned version,
custom directory, or downloading the script for review, see
[Installation](docs/installation.md#install-scripts).

**Docker**

```sh
docker run --rm -p 127.0.0.1:4590:4590 alphnology/palomar:0.1.2
```

**Binary download (macOS, Linux and Windows)**

Download the archive matching your operating system and architecture from
[GitHub Releases](https://github.com/alphnology/palomar/releases/latest), extract it,
and run `./palomar` (`.\palomar.exe` in Windows PowerShell).

<details>
<summary>Build from source</summary>

With Rust 1.94 and Node 24.22.1 installed:

```sh
git clone https://github.com/alphnology/palomar.git
cd palomar
make run
```

For an API-only build, use `cargo run --locked`. See
[Contributing](CONTRIBUTING.md) for development commands.

</details>

Palomar listens on `http://127.0.0.1:4590`. Keep it running while you try the steps below.

**2. Point your code at it.** Replace `https://graph.facebook.com` with
`http://127.0.0.1:4590` and use the seeded resources:

| What | Value |
|---|---|
| Access token | `EMULATOR_TOKEN` (any non-empty token works in the default `lenient` mode) |
| WABA ID | `1000000000000101` |
| Business phone number ID | `1000000000000201` |
| Simulated users | Ana `15551230001`, Ben `15551230002` |
| Webhook app secret | `emulator-app-secret` |

Already have a token and secret in your config? Set `PALOMAR_TOKEN` and
`PALOMAR_APP_SECRET` to match, rather than changing the code under test.

**3. Watch it arrive.** Open `http://127.0.0.1:4590/simulator` to see Ana's phone, or
`/portal` for messages, webhooks, templates and settings. Full walkthrough:
[Getting started](docs/getting-started.md).

## A 30-second tour

```sh
B=http://127.0.0.1:4590; AUTH='Authorization: Bearer EMULATOR_TOKEN'; JSON='Content-Type: application/json'

# Send as the business, exactly as your bot would
curl -H "$AUTH" -H "$JSON" $B/v26.0/1000000000000201/messages \
  -d '{"messaging_product":"whatsapp","to":"15551230001","type":"text","text":{"body":"Your order shipped"}}'

# Make a simulated user write back; your webhook receives a signed `messages` event
curl -H "$JSON" $B/_palomar/sessions/15551230001/messages -d '{"type":"text","text":{"body":"Thanks!"}}'

# Take a user offline: messages stay at `sent` until they come back
curl -X PATCH -H "$JSON" $B/_palomar/sessions/15551230002 -d '{"online":false}'

# Make the next text to Ana fail with Meta's error 131049
curl -H "$JSON" $B/_palomar/faults \
  -d '{"recipient":"15551230001","message_type":"text","mode":"sync","code":131049,"count":1}'

# Create a template; it's approved about a second later, then you can send it
curl -H "$AUTH" -H "$JSON" $B/v26.0/1000000000000101/message_templates \
  -d '{"name":"order_ready","language":"en_US","category":"UTILITY","components":[{"type":"BODY","text":"Hi {{1}}, order {{2}} is ready","example":{"body_text":[["Ana","#4821"]]}}]}'

# Check what happened, then start clean for the next test
curl $B/_palomar/conversations
curl -X POST $B/_palomar/reset
```

## What can you test?

| Use case | What Palomar gives you |
|----------|------------------------|
| **Bot end-to-end tests** | Drive a conversation from the user's side and assert on what your bot sent back, in CI, with no network |
| **Webhook handlers** | Meta's verification handshake, `X-Hub-Signature-256` over the exact bytes, retries, and a journal of every delivery |
| **Error and retry paths** | Inject Meta error codes, HTTP 429/503 and delays; offline users; backdated inbound messages for the 24-hour window |
| **Templates** | Create, review (approve, reject or pause by name or by hand), and send with positional or named parameters, media headers and buttons |
| **Interactive messages and Flows** | Reply buttons, lists, CTA URLs, location requests, and Flows with endpoint data exchange |
| **Media** | Uploads, resumable uploads, sending by ID or by `link` (Palomar downloads and checks it, like Meta) |
| **Multi-tenant setups** | Several businesses, WABAs and business numbers, with WABA-scoped tokens |
| **Demos** | Show a WhatsApp flow on screen without a phone or a Meta account |

## Why Palomar

- **The real wire contract.** Graph routes, request shapes, response bodies, error
  envelopes and webhook payloads follow Meta's documentation, version `v26.0`. Errors
  carry Meta's codes (`131026`, `131047`, `132001`, `130429`…), so your error handling
  runs for real.
- **Both sides of the conversation.** Simulated users send text, media, locations and
  button replies, read messages, and go offline, through a small HTTP API or a phone
  simulator in the browser.
- **Deterministic and fast to reset.** Seeded IDs are fixed, delays are configurable
  (100 ms per step by default), and `POST /_palomar/reset` returns a clean instance
  between tests.
- **Webhooks you can trust.** HMAC-SHA256 signatures over the exact bytes, Meta's
  callback precedence (phone, then WABA, then app), bounded retries and redelivery.
- **Local traffic visibility.** [Bounded summaries](docs/testing.md#local-traffic-summaries)
  group requests, status observations and callback attempts by account and time,
  with explicit coverage limits.
- **One small dependency.** A single Rust binary with the UI embedded, or a distroless
  container image. State lives in memory, or in a file with `--persist`.
- **Checked against real clients.** CI replays requests from
  [Paloma](https://github.com/alphnology/paloma) and applies a
  [setup-as-code example](examples/paloma-iac/README.md) with its release binary, and a
  release gate drives the [Pywa](https://github.com/david-lev/pywa) 4.5.0 SDK, including
  its webhook signature checks. See [Client compatibility](docs/testing.md#client-compatibility).

## Palomar vs. testing against Meta

| | Meta test number | Mocking your HTTP client | Palomar |
|---|---|---|---|
| Meta app, token and phone | Required | Not needed | Not needed |
| Webhooks to your machine | Public HTTPS with a valid certificate (a tunnel) | Payloads you write by hand | Signed and delivered to `localhost` |
| The user's side | A real phone | Not modeled | Simulated users, scripted or clicked |
| Failure paths | Hard to trigger | Whatever you hand-code | Fault injection with Meta's codes |
| Request and response shapes | Real | Only as good as your mock | Meta's documented shapes |
| Clean state per test | No | Yes | `POST /_palomar/reset` |
| Runs offline and in CI | No | Yes | Yes |

Palomar doesn't replace a final check against Meta before launch: business
verification, real template review and pricing happen only there.

## What it emulates

| Area | Highlights | Docs |
|---|---|---|
| Messages | Text, media, location, contacts, reactions, quoted replies, typing, read receipts | [Messaging](docs/messaging.md) |
| Interactive | Reply buttons, lists, CTA URL buttons, location requests | [Messaging](docs/messaging.md#reply-buttons-and-lists) |
| Templates | Management, review, positional and named parameters, media headers, buttons, booking appointment details, Marketing Messages API sends | [Templates](docs/templates.md) |
| Flows | Management, assets, publish and deprecate, static and endpoint Flows with encrypted data exchange | [Flows](docs/flows.md) |
| Media | Upload, retrieve, delete, send by ID or link, resumable uploads | [Media](docs/media.md) |
| Webhooks | Verification, app, WABA and phone callbacks, signatures, retries, journal, synthetic test events | [Webhooks](docs/webhooks.md) |
| Calling | Call settings, user and business-initiated calls, call permissions, `calls` webhooks; signaling only, no audio | [API coverage](docs/api-coverage.md) |
| Accounts and numbers | Businesses, WABAs, number registration and verification, display names, business profiles, identity-change checks | [Accounts](docs/accounts.md) |
| More | Conversational automation, blocking, QR codes, contact book, business usernames, business-scoped user IDs, scoped credentials | [API coverage](docs/api-coverage.md) |

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/screenshots/portal-dark.png">
  <img alt="The Palomar developer portal: account overview with message counts, connection details and live activity" src="assets/screenshots/portal-light.png">
</picture>

## Use it in tests

Start Palomar once per test session, reset it before each test, and wait on state
instead of sleeping:

```python
def test_business_message_is_delivered(palomar):
    call("POST", "/_palomar/reset")
    sent = call("POST", "/v26.0/1000000000000201/messages", {
        "messaging_product": "whatsapp", "to": "15551230001",
        "type": "text", "text": {"body": "Your order shipped"},
    }, token="EMULATOR_TOKEN")
    wamid = sent["messages"][0]["id"]
    wait_for(lambda: any(m["id"] == wamid and m["status"] == "delivered"
                         for m in call("GET", "/_palomar/conversations")["data"]))
```

The full pytest fixture, a Node test, fault injection, templates and media are in the
[recipes](skills/palomar/references/recipes.md). Use `--port 0` to give each parallel
worker its own instance; the startup summary prints the address.

## Use it from an AI agent

Palomar ships an [agent skill](skills/palomar/SKILL.md) that teaches coding agents such
as Claude Code or Codex to start Palomar, point a bot at it, drive simulated users,
check signed webhooks and write tests against it. Install it for your user:

```sh
cp -R skills/palomar ~/.claude/skills/
```

To share it with everyone working in one project, copy it to that repo's
`.claude/skills/palomar/`, or `.agents/skills/palomar/` for agents that read that
directory. Then ask something like *"write an end-to-end test for the order bot
against Palomar"*.

## Documentation

- **Guides:** [Getting started](docs/getting-started.md) · [Configuration](docs/configuration.md) · [Portal and simulator](docs/simulator.md) · [Testing](docs/testing.md) · [Containers](docs/containers.md)
- **Reference:** [API coverage](docs/api-coverage.md) · [Messaging](docs/messaging.md) · [Media](docs/media.md) · [Templates](docs/templates.md) · [Flows](docs/flows.md) · [Webhooks](docs/webhooks.md) · [Accounts](docs/accounts.md)
- **Project:** [Architecture](docs/architecture.md) · [Contributing](CONTRIBUTING.md)

## Contributing

Palomar is a Rust 2024 workspace: [Axum](https://docs.rs/axum) on
[Tokio](https://tokio.rs) for the server, a pure `palomar-domain` crate for validation
and lifecycle rules, and a React and TypeScript UI embedded at build time.

```sh
make            # list the targets
make test       # Rust and UI unit tests
make check      # the full CI preflight, including the UI
make test-browser
```

Start with [Architecture](docs/architecture.md) and [CONTRIBUTING.md](CONTRIBUTING.md).
Commits follow [Conventional Commits](https://www.conventionalcommits.org), and
[release-plz](https://release-plz.dev) turns them into versions, a changelog and
GitHub Releases. Bug reports, compatibility gaps against Meta's docs, and real-world use cases are welcome.

## License

[MIT](LICENSE)

---

<p align="center"><sub>Palomar is an independent open-source project and is <b>not affiliated with, endorsed by, or sponsored by</b> WhatsApp LLC or Meta Platforms, Inc. WhatsApp is a trademark of WhatsApp LLC.</sub></p>
