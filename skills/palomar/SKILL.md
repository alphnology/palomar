---
name: palomar
description: Run and drive Palomar, a local WhatsApp Cloud API emulator, to develop and test WhatsApp bots and integrations without Meta. Use when code calls graph.facebook.com WhatsApp endpoints (/{phone}/messages, media, templates, webhooks), when a test needs a fake WhatsApp user to send or receive messages, when verifying webhook handling and X-Hub-Signature-256, or when the user mentions Palomar, port 4590, /_palomar, or a WhatsApp emulator or simulator.
---

# Palomar

Palomar emulates Meta's WhatsApp Cloud API on your machine. The business side uses the
real Graph API shape (`/v26.0/{phone-id}/messages`, media, templates, webhooks). The
user side is simulated: you create fake WhatsApp users and make them send messages,
read, go offline, and tap buttons through a local control API under `/_palomar`. Every
event is delivered to your webhook, signed like Meta's.

Use it to run a bot end to end in tests: point the SDK's base URL at Palomar, make a
simulated user write to the bot, and assert on what the bot sent back.

## Start it

Pick whichever is available, in this order:

```sh
palomar                                   # a release binary on PATH
docker run --rm -p 127.0.0.1:4590:4590 palomar:local   # image built with `make docker`
make run                                  # from a Palomar checkout (embeds the UI)
cargo run --locked                        # from a checkout, API only, no UI
```

It listens on `http://127.0.0.1:4590`. Check it with `curl -s http://127.0.0.1:4590/health`.
Use `--port 0` for a free port in parallel test runs; the startup summary prints the
address. State is in memory and disposable unless you pass `--persist path/state.json`.

The portal (`/portal`) and phone simulator (`/simulator`) are for people. As an agent,
use the HTTP APIs below; open the UI only when the user wants to look.

## Seeded defaults

| What | Value |
|---|---|
| Graph base URL | `http://127.0.0.1:4590/v26.0` (any `vNN.N` works) |
| Access token | `EMULATOR_TOKEN` (`lenient` mode accepts any non-empty token) |
| App ID | `1000000000000001` |
| WABA ID | `1000000000000101` |
| Business phone number ID | `1000000000000201` |
| Simulated users | Ana `15551230001`, Ben `15551230002` |
| App secret (webhook HMAC) | `emulator-app-secret` (`PALOMAR_APP_SECRET`) |
| Webhook verify token | `emulator-verify-token` (what the example receiver expects) |

Set `PALOMAR_TOKEN` and `PALOMAR_APP_SECRET` to match the values your code already
uses, rather than changing the code under test.

## The core loop

1. **Point the code at Palomar.** Replace `https://graph.facebook.com` with
   `http://127.0.0.1:4590`, and use the seeded IDs and token.
2. **Register the webhook.** Palomar performs Meta's verification handshake against
   your receiver before it saves the callback:

   ```sh
   curl -X PUT -H 'Content-Type: application/json' http://127.0.0.1:4590/_palomar/webhook \
     -d '{"scope":"app","callback_url":"http://127.0.0.1:3000/webhook","verify_token":"emulator-verify-token","fields":["messages"]}'
   ```
3. **Make a user write to the business.** The bot receives a signed `messages` webhook:

   ```sh
   curl -H 'Content-Type: application/json' \
     http://127.0.0.1:4590/_palomar/sessions/15551230001/messages \
     -d '{"type":"text","text":{"body":"Hi"}}'
   ```
4. **Send as the business**, as the bot would:

   ```sh
   curl -H 'Authorization: Bearer EMULATOR_TOKEN' -H 'Content-Type: application/json' \
     http://127.0.0.1:4590/v26.0/1000000000000201/messages \
     -d '{"messaging_product":"whatsapp","to":"15551230001","type":"text","text":{"body":"Hello"}}'
   ```
5. **Assert.** `GET /_palomar/conversations` lists every message with its direction
   and status; `GET /_palomar/webhooks` lists the signed captures and delivery attempts.
6. **Reset between tests** with `POST /_palomar/reset`. It reseeds everything and
   cancels pending work; IDs are never reused within a process.

## Behavior to expect

- A Graph `200` means **accepted**. Statuses then move `sent` → `delivered` → `read`
  after short delays (100 ms each by default). Poll `/_palomar/conversations`, or wait
  for the status webhook, instead of sleeping for a fixed time.
- An offline user (`PATCH /_palomar/sessions/{wa_id}` with `{"online":false}`) holds
  messages at `sent` until it comes back online.
- Sending to an unknown number creates that user, unless Palomar was started with
  `--no-auto-create-sessions`, in which case the message fails with `131026`.
- Errors use Graph's envelope and Meta's codes (`131009`, `131047`, `132001`, …), so
  the bot's error handling is exercised for real.
- Webhook bodies are signed with HMAC-SHA256 over the exact bytes, in
  `X-Hub-Signature-256: sha256=…`. Verify before parsing, and never reformat the body.
- Media sent by `link` is downloaded by Palomar before it is sent, so a `localhost`
  file server works. A bad link fails the message with `131053`.

## References

- [references/control-api.md](references/control-api.md): simulated users, inbound
  message types, reads, faults, settings and state endpoints.
- [references/webhooks.md](references/webhooks.md): callback setup and routing,
  signature checks, retries and the journal.
- [references/recipes.md](references/recipes.md): pytest and Node test loops, fault
  injection, templates and media.

When in doubt, the [Palomar docs](https://github.com/hectorvent/palomar/blob/main/docs/README.md)
are the full reference; `GET /_palomar/state` shows the live resources (WABAs, numbers,
users, templates).
