# Getting started

Run Palomar, open the portal and the phone simulator, and make a first message
round trip between a business number and a simulated user.

## Run locally

Install a release with Homebrew or the [installation scripts](installation.md#install-scripts),
then run `palomar`. Releases include the portal and simulator.

### Build from source

Install Rust through rustup; the repository selects Rust 1.94 with rustfmt and Clippy.
The API server needs no Node installation or frontend build:

```sh
cargo run --locked
```

To include the developer portal and user simulator, use Node 24.22.1 (pinned in
`.node-version`) and npm 11.6.2:

```sh
npm ci --prefix ui
npm run build --prefix ui
cargo run --locked --features embed-ui
```

Open `http://127.0.0.1:4590/portal` or `http://127.0.0.1:4590/simulator`.
Without `embed-ui`, these URLs show setup instructions with HTTP 503. Full builds
embed generated files at compile time; the binary does not read `ui/dist` at runtime.

The default address is `http://127.0.0.1:4590`. Try:

```sh
curl http://127.0.0.1:4590/health
curl http://127.0.0.1:4590/_palomar/state
curl -H 'Authorization: Bearer EMULATOR_TOKEN' \
  http://127.0.0.1:4590/v26.0/1000000000000201
curl -H 'Authorization: Bearer EMULATOR_TOKEN' \
  http://127.0.0.1:4590/v26.0/1000000000000101/phone_numbers
```

## Text round trip

In `/portal`, send a business text to Ana (`15551230001`) or Ben (`15551230002`).
In `/simulator`, reply from that user's phone, click **Mark read** for delivered
business messages, or go offline to hold delivery. Inspect captured payloads and
signatures in the portal's webhook journal.

The account's **Messages** page lists every message sent or received by its numbers,
newest first, with its type, business number, user, live status, and message ID; a
failed message shows its error code and details. Filter by text or status; messages
sent through the Graph API appear there as they change.

The same loop works through HTTP:

```sh
curl -H 'Authorization: Bearer EMULATOR_TOKEN' -H 'Content-Type: application/json' \
  http://127.0.0.1:4590/v26.0/1000000000000201/messages \
  -d '{"messaging_product":"whatsapp","to":"15551230001","type":"text","text":{"body":"Hello from the business"}}'
curl -H 'Content-Type: application/json' \
  http://127.0.0.1:4590/_palomar/sessions/15551230001/messages \
  -d '{"type":"text","text":{"body":"Hi from Ana"}}'
curl http://127.0.0.1:4590/_palomar/conversations
curl http://127.0.0.1:4590/_palomar/webhooks
```

A successful Graph response means **accepted**. After the configured delays, the
message becomes `sent`, then `delivered` if its simulated user is online. Offline
messages remain sent until the user comes online and the delivery delay has elapsed.
Recipient phones show business messages only after delivery; queued and failed texts
remain available in the conversation API and webhook journal.
Reading affects delivered messages only; it never skips lifecycle stages. Repeating
read or online actions does not duplicate status webhooks. Inbound text starts as
`delivered`; Graph `status: "read"` marks it and earlier inbound messages in that
conversation read, without emitting another inbound webhook.

Add `"typing_indicator":{"type":"text"}` to the same Graph read request to show
that business typing in the simulated user's chat. The request requires the inbound
message ID and write access to its owning phone. Other indicator types and extra
indicator keys fail before read state changes. For a blocked or deleted simulated
user, the request still succeeds and marks the message read, but no indicator is
shown; Meta documents no typing-specific errors. An indicator lasts 25 seconds;
repeating the request refreshes it. As on Meta, a business reply clears the
indicator once accepted, even before delivery or if delivery later fails; blocking
the user, deleting the user, or reset also clears it. At most 4096 indicators are
active; a new one replaces the one closest to expiring rather than failing the
request. Live snapshots restore currently active
indicators after reconnect; indicators are hidden while the simulator is disconnected
or the user is offline. Typing is transient and does not survive restart. This follows
Meta's [typing indicators](https://developers.facebook.com/docs/whatsapp/cloud-api/typing-indicators)
documentation and matches the request emitted by pinned Pywa's `indicate_typing` method.

Automatic reads are disabled by default. Enable them with `--auto-read` /
`PALOMAR_AUTO_READ=true` or runtime `auto_read: true`. Set the delivery-to-read delay
with `--auto-read-delay-ms` / `PALOMAR_AUTO_READ_DELAY_MS` or runtime
`auto_read_delay_ms` (0–60000 ms, default 1000). Only delivered messages are eligible;
an offline user waits until coming online. Manual reads and automatic reads share
one monotonic status transition, so they emit a single signed read webhook.
Existing automatic-read deadlines keep their settings when preferences change.
Deleting a user cancels their pending automatic reads; reset and restart discard
all pending activity. Restoring a checkpoint retains delivered history without
scheduling new reads. One tracked scheduler handles bounded typing and read activity.

Unknown recipients are auto-created by default. With `--no-auto-create-sessions`,
they instead fail asynchronously with code `131026`. With `--enforce-window`, a
simulated user must send inbound text within the preceding 24 hours; otherwise the
accepted outbound message fails with code `131047`. A failed message is terminal.
Optional reply `context.message_id` must refer to the same conversation. Callback
data is echoed in outbound status events.

Text is limited to 4096 Unicode characters, callback data to 512, simulated users to
128, retained messages to 1024, and pending lifecycle tasks to 256. Like Meta, sends
never fail because history is full: the oldest delivered, read, or failed message is
dropped instead, and pending messages stay until their delivery finishes. Incoming
reactions and accepted/sent reactions protect their targets from eviction until those
reactions settle. Replies and new reactions cannot target a message already dropped.
More than 256 pending messages returns Meta's throughput error, code `130429` "Rate limit hit", with HTTP 429 (Meta
does not document the status). Other emulator capacity errors return code `4` with
HTTP 429. Reset clears message history. The webhook journal retains the latest
256 captures, evicting its oldest entries without deleting conversation messages.
Timers are bounded to 0–60000 ms; lifecycle tasks are tracked and cancelled on reset
or shutdown.
