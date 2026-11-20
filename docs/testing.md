# Testing with Palomar

Inject failures, tune timing at runtime, and check real SDKs against the emulator.
For ready-made pytest and Node loops, see the
[agent skill recipes](../skills/palomar/references/recipes.md).

## Fault injection

Fail the next two text sends to Ana asynchronously:

```sh
curl -H 'Content-Type: application/json' http://127.0.0.1:4590/_palomar/faults \
  -d '{"recipient":"15551230001","message_type":"text","mode":"async","code":131049,"count":2}'
```

`sync` faults return a Graph error before accepting a message; `async` faults return
an accepted message and later emit a terminal failed-status webhook. Rules match
the selected `message_type` (`text` by default, `template`, `image`, `document`,
`audio`, `video`, or `sticker`), in creation order,
optionally by recipient. Invalid input,
inbound messages, and read actions do not consume a rule. Up to 64 rules are retained,
with counts 1–1000 and codes 1–999999. Exhausted rules remain visible with zero remaining;
delete a specific rule, clear them with `DELETE /_palomar/faults`, or reset state.

Injected errors carry Meta's documented description for the code as
`error_data.details` (for example `131026` gives "Unable to deliver message."); codes Meta
does not list keep "Fault injected by emulator.". The title is Meta's documented one where
the reference gives it (for example `132018` "Template validation error"), otherwise the
one Palomar already returns for that code (for example `131026` "Message undeliverable");
other codes keep "Injected error", because Meta does not publish titles for most codes.
The portal's API log shows the Graph error of each failed Graph request and names
the resource each route acts on (`/{version}/{phone}/messages`); expanding a row shows its
request summary, request ID (the response's `fbtrace_id`), WABA, and logged error. A
request a `sync` rule rejected says "Failed by fault rule" with the rule's message type,
recipient, and code, and links to the Faults page (or Settings for an instance-wide rule);
`/_palomar/requests` and the live `request_recorded` event carry that rule as `fault`
(`waba_id`, `id`, `message_type`, `recipient`). The Graph error body itself is unchanged.
An `async` rule fails the message later, so its request stays successful. Send
forms show the returned message or media ID.

## Runtime settings and fault controls

`GET /_palomar/settings` returns nonsecret runtime preferences. `PUT` applies a JSON
partial update atomically, rejecting unknown keys, wrong types, or invalid ranges:

- `auth_mode`: `lenient` or `strict`.
- `sent_delay_ms`, `delivered_delay_ms`, `template_review_delay_ms`, `auto_read_delay_ms`: 0–60000.
- `enforce_window`, `auto_create_sessions`, `auto_review_templates`, `auto_read`: booleans.
- `webhook_timeout_ms`, `webhook_retry_delay_ms`: 1–10000.
- `webhook_max_attempts`: 1–5.

Changes affect future validation/scheduling. Existing scheduled deadlines and active
webhook delivery runs retain their timing/retry settings. Enabling auto-review does
not review existing pending templates; disabling it does not cancel already scheduled reviews.
For an existing pending template, edit/resubmit it or review it manually.
Reset preserves preferences; restart reloads CLI/environment defaults. Tokens, secrets,
bind address, public URL, and media capacity remain startup configuration. Portal
settings and fault panels provide the same controls; fault rules support each
implemented outbound message type, including location, contacts, and interactive messages.

## Client compatibility

Ordinary Rust tests replay nine requests emitted by Paloma 0.1.0;
no sibling checkout or client install is needed. An opt-in live runner executes the
actual Paloma HTTP, multipart, response/error, and webhook flows against a fresh
strict-mode instance. Run it with:

```sh
cargo build --locked
PALOMAR_PALOMA_BIN=/absolute/path/to/paloma node compat/paloma/live.mjs
```

The live run passes locally against Paloma 0.1.0. The manual **Paloma client
compatibility** workflow accepts a published immutable client commit and can run
once both projects are on GitHub. A second gate for **Pywa 4.5.0** runs with
`sh scripts/verify-pywa.sh` (Python 3.10+ and package-index access). It drives the
real SDK over loopback HTTP against a fresh Palomar process, and Pywa's own handlers
verify, check signatures on, and parse the webhooks it receives. The gate passes
locally and is part of `scripts/verify-release.sh`. Meta's archived Node SDK is not
claimed as tested.
