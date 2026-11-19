<p align="center">
  <img src="assets/palomar-wordmark.svg" alt="Palomar" width="440">
</p>

# WhatsApp Cloud API, locally

Palomar is the local emulator companion to Paloma. It is being built as one Rust
binary with a developer portal and multi-user simulator. The API is at an early
stage: **text/media/location/contact messaging, reply buttons/lists, positional text
templates, verified webhooks, multi-WABA accounts, multi-number controls, runtime settings, and opt-in
checkpoints are implemented**.
See the implementation plan below for remaining compatibility and UI work.

## Run locally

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

## Local browser access

Requests require a loopback Host/authority or the exact configured listener/public
origin. `localhost`, loopback IPs (including IPv6), and mapped loopback Docker ports
are accepted. For LAN/proxy names, set `PALOMAR_PUBLIC_URL` to the intended origin;
binding `0.0.0.0` does not allow arbitrary hostnames. Forwarded headers are not trusted.
Browser Origin must match the request/public origin; the loopback Vite origin on
HTTP port 5173 is also allowed through the development proxy. Null/hostile origins
and cross-site requests without a trusted Origin are rejected before bodies or SSE.
Read-only top-level page navigations (GET/HEAD with `Sec-Fetch-Mode: navigate` and
`Sec-Fetch-Dest: document`) are allowed, so links to `/portal` or a QR preview from other
sites and local apps open normally; frames and subresources are not. `GET /health` and
`GET /_palomar/health` skip the authority check so probes can use any host name.
CLI/SDK calls can omit browser headers. Local controls remain administrative tools;
this request policy does not turn them into authenticated remote administration.

### Light and dark themes

The portal, the simulator and the one-user chat page come in light and dark themes.
The switch in the top bar picks **Light**, **Dark**, or **System**, which follows the
operating system's setting and is the default. The choice is saved in that browser's
local storage, applies to every Palomar page there, and never reaches the server. The
simulated phones switch to WhatsApp's own dark colors.

## Configuration

Flags override their corresponding environment variables. Defaults are deterministic.

| Flag | Environment | Default |
|---|---|---|
| `--host` | `PALOMAR_HOST` | `127.0.0.1` |
| `--port` | `PALOMAR_PORT` | `4590` (use `0` for an assigned port) |
| `--persist` | `PALOMAR_PERSIST` | Disabled |
| `--auth-mode` | `PALOMAR_AUTH_MODE` | `lenient` |
| Environment only | `PALOMAR_TOKEN` | `EMULATOR_TOKEN` |
| Environment only | `PALOMAR_APP_SECRET` | `emulator-app-secret` |
| `--sent-delay-ms` | `PALOMAR_SENT_DELAY_MS` | `100` |
| `--delivered-delay-ms` | `PALOMAR_DELIVERED_DELAY_MS` | `100` |
| `--no-auto-create-sessions` | `PALOMAR_NO_AUTO_CREATE_SESSIONS` | `false` |
| `--enforce-window` | `PALOMAR_ENFORCE_WINDOW` | `false` |
| `--webhook-timeout-ms` | `PALOMAR_WEBHOOK_TIMEOUT_MS` | `3000` |
| `--webhook-max-attempts` | `PALOMAR_WEBHOOK_MAX_ATTEMPTS` | `3` |
| `--webhook-retry-delay-ms` | `PALOMAR_WEBHOOK_RETRY_DELAY_MS` | `500` |
| `--template-review-delay-ms` | `PALOMAR_TEMPLATE_REVIEW_DELAY_MS` | `1000` |
| `--no-auto-review-templates` | `PALOMAR_NO_AUTO_REVIEW_TEMPLATES` | `false` |
| `--media-store-bytes` | `PALOMAR_MEDIA_STORE_BYTES` | `134217728` (128 MiB) |
| `--allow-http-flow-endpoints` | `PALOMAR_ALLOW_HTTP_FLOW_ENDPOINTS` | `false` |
| Environment only | `PALOMAR_PUBLIC_URL` | Listener origin |

`lenient` accepts any nonempty nonreserved token without whitespace as an admin.
`strict` accepts the configured admin token and valid issued credentials. Tokens
starting with `palomar_scoped_` always require an active issued credential; this
prefix is reserved and cannot be used for `PALOMAR_TOKEN`. Graph routes accept Bearer authorization or `access_token` in
parameters. An Authorization header takes precedence, then body parameters, then
query parameters. JSON and URL-encoded bodies are supported, up to 1 MiB; media and Flow asset
uploads also accept bounded multipart/form-data. Request handlers have a 30-second deadline;
established live streams stay open until disconnect or shutdown.

Emulator controls are unauthenticated local development endpoints. Binding to
`0.0.0.0` exposes them to the network; use the default loopback address for local work.
State is in memory and is recreated on restart. `POST /_palomar/reset` reseeds the
resource database, messages, media files, and captured webhooks, and cancels pending work.
Startup configuration and request diagnostics are retained. Resource IDs are not
reused within a process, including across resets.

## Implemented API

Local administration and SSE use `/_palomar/*`. Scripts written for the former
`/_emulator/*` paths need the [migration guide](docs/api-path-migration.md).

- `GET /health` and `GET /_palomar/health`: service health/version.
- `GET /`: redirects to the developer portal (`/portal`).
- `GET /_palomar/state`: seeded resource data and auth mode, without credentials.
- `POST /_palomar/reset`: restore seeded resources.
- `GET /_palomar/requests`: latest 256 completed requests (method, route template,
  status, correlation ID, and server-resolved WABA attribution when applicable). Raw URLs, headers, bodies, and tokens are omitted.
- `GET /_palomar/events`: live Server-Sent Events (SSE) for both UIs.
- `GET /portal` and `GET /simulator`: embedded React shells (with `embed-ui`).
- `GET /{version}/{id}`: business, app, WABA, phone, catalog, or uploaded media metadata.
- `GET/POST /_palomar/credentials`, `DELETE /_palomar/credentials/{id}`: issue/list/revoke scoped local tokens.
- `GET/POST /_palomar/businesses`, `PATCH/DELETE /_palomar/businesses/{id}`: local business management.
- `GET/POST /_palomar/wabas`, `PATCH/DELETE /_palomar/wabas/{id}`: local account management.
- `GET /{version}/{business}/owned_whatsapp_business_accounts`: owned WABAs.
- `POST /{version}/{phone}/media`: upload one multipart file.
- `DELETE /{version}/{media-id}`: delete uploaded media.
- `GET/HEAD /_media/{id}`: authenticated download using a signed, expiring URL.
- `GET /_palomar/media`: media metadata, without file bytes.
- `POST /_palomar/media?phone_number_id=…`: store a file a simulated user will send
  (multipart `file`, optional `type`), owned by that business number; no Graph token.
- `GET /{version}/{waba}/phone_numbers`: list business numbers.
- `POST /{version}/{phone}/messages`: send text, media, location, contacts, reply buttons/lists, CTA URL buttons, location requests, reactions, or approved templates; mark inbound messages read.
- `POST /{version}/{phone}/marketing_messages`: send an approved MARKETING template through the Marketing Messages API. Other types and requests containing `status` fail with #100; other template categories fail with #134100. Mark messages read through `/messages`. `product_policy` (`CLOUD_API_FALLBACK` or `STRICT`) and boolean `message_activity_sharing` are validated; every number counts as onboarded, so the policy never reroutes.
- `GET/POST /_palomar/sessions`: list/create simulated users.
- `PATCH/DELETE /_palomar/sessions/{wa_id}`: rename, change online status, or delete safely.
- `POST /_palomar/sessions/{wa_id}/messages`: send supported inbound messages/replies.
- `POST /_palomar/phone_numbers`: provision a local business number.
- `GET/PUT /_palomar/settings`: inspect/update nonsecret runtime preferences.
- `POST /_palomar/sessions/{wa_id}/read`: mark delivered business messages read.
- `GET /_palomar/conversations`: chronological message records (each includes its
  user, business number, direction, status, and optional failure).
- `GET /_palomar/webhooks`: signed captures and delivery attempt records.
- `POST /_palomar/webhooks/{id}/redeliver`: start another delivery run.
- `GET/PUT /_palomar/webhook`: inspect/configure verified app, WABA, or phone callbacks.
- `POST /_palomar/webhook/verify`: re-run the verification handshake against a saved
  callback (`scope`, `verify_token`, and `waba_id` or `phone_number_id`) without changing it.
- `GET/POST/DELETE /_palomar/faults` and `DELETE /_palomar/faults/{id}`: manage faults.
- `GET/POST/DELETE /{version}/{app}/subscriptions`: app webhook registration.
- `GET/POST/DELETE /{version}/{waba}/subscribed_apps`: WABA activation and overrides.
- `POST /{version}/{phone}` with `webhook_configuration`: verify/set a phone override.
- `POST /{version}/{phone}/register`, `/deregister`, `/request_code`, `/verify_code`:
  simulate registration and verification.
- `POST /{version}/{phone}` with `pin`: set a six-digit two-step PIN.
- `GET/POST /{version}/{phone}/whatsapp_business_profile`: read/patch business profiles.
- `POST /{version}/{phone}/conversational_automation`: set the welcome-message toggle,
  ice breakers, and commands; read them with `GET /{version}/{phone}?fields=conversational_automation`.
- `GET/POST/DELETE /{version}/{phone}/block_users`: manage a per-number block list.
- `GET/POST/DELETE /{version}/{phone}/message_qrdls`: manage local QR preview records.
- `GET/DELETE /{version}/{phone}/message_qrdls/{code}`: read/delete a specific record.
- `GET/POST/DELETE /{version}/{waba}/message_templates`: list/create/delete templates.
- `GET/POST /{version}/{template-id}`: read/edit a template.
- `GET /_palomar/templates`: current template records.
- `POST /_palomar/templates/{id}/review`: manually simulate a review decision.

Any numeric `vNN.N` version is accepted. Node reads support comma-separated `fields`;
`id` is always included. Unsupported Graph operations return an explicit error.
Responses include `x-request-id`; Graph errors use the same value as `fbtrace_id`.
Set `RUST_LOG=debug` for structured request diagnostics on stderr.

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

## Business-scoped user IDs

Palomar follows Meta's [business-scoped user ID](https://developers.facebook.com/documentation/business-messaging/whatsapp/business-scoped-user-ids/)
(BSUID) changes for the APIs it implements. Every simulated user has a BSUID such as
`US.01002758161833993199`: the ISO country of their phone number, a period, and
20 digits. IDs are scoped to the WABA's business portfolio, so all WABAs of one
business see the same ID and other businesses see a different one.

- **Sending:** set `recipient` to a BSUID instead of `to`. If both are present, `to`
  wins, as on Meta. The response echoes the identifier used:
  `{"input":"US.…","user_id":"US.…"}` for a BSUID, `{"input":…,"wa_id":…}` for a phone number.
- **Incoming messages:** `contacts[].user_id` and `messages[].from_user_id` carry the BSUID.
- **Statuses:** `sent`, `delivered`, and `read` webhooks include a `contacts` block
  (`profile.name`, `wa_id`, `user_id`) and `statuses[].recipient_user_id`. `failed`
  webhooks omit `contacts`, and include `recipient_user_id` only when the message was
  sent to the BSUID.
- **Blocking:** block-list entries accept `user_id` in place of `user`; GET adds `user_id`.

Simulated users have no usernames, so phone numbers are always included (`wa_id`,
`from`, `recipient_id`). Creating a user, or sending to a new number with
auto-creation on, fails with `131009` when the number's calling code has no ISO
country (for example `+800`). Numbers that match no region of their calling code,
such as the fictional `555` numbers, use that code's main region (`US` for `+1`).

Known limits, since Meta documents the format but not these cases:

- Meta does not publish how BSUIDs are generated, so the 20 digits are Palomar's own
  stable hash of the portfolio and phone number.
- A well-formed BSUID that matches no simulated user in the sender's portfolio returns
  `131009`; Meta only says such sends fail.
- WABAs whose business is unknown scope IDs to the WABA itself.
- A checkpoint saved before this change may hold a simulated user whose number has
  no country. Their webhooks carry no BSUID fields, although Meta includes a BSUID
  in every messages webhook. Delete such users; they cannot be recreated.
- Usernames, parent BSUIDs (`US.ENT.…`, rejected with `131009`), the contact book,
  and the `131062` authentication-template restriction are not emulated.

## Webhook delivery

Start the included local receiver in a separate terminal:

```sh
node examples/webhook-receiver.mjs
```

In `/portal`, enter `http://127.0.0.1:3000/webhook`, verification token
`emulator-verify-token`, and click **Verify and save callback**. The receiver verifies
POST signatures with the seeded app secret and prints received payloads. If you
changed `PALOMAR_APP_SECRET`, supply the same value to both processes. It also accepts
`WEBHOOK_VERIFY_TOKEN` and `RECEIVER_PORT` for receiver configuration.

The local control API performs the same verification and activates the WABA:

```sh
curl -X PUT -H 'Content-Type: application/json' \
  http://127.0.0.1:4590/_palomar/webhook \
  -d '{"scope":"app","callback_url":"http://127.0.0.1:3000/webhook","verify_token":"emulator-verify-token","fields":["messages"]}'
```

`scope` may be `app`, `waba`, or `phone` (with `phone_number_id`). A nonempty callback
URL is committed only after the receiver returns HTTP 200 with the exact
`hub.challenge` (a ten-digit integer, as Meta sends) from a GET containing
`hub.mode=subscribe` and `hub.verify_token`. A failed handshake says whether the URL
could not be reached, timed out, or answered with the wrong status or body. Empty `callback_url` clears that scope without a handshake. Control writes activate
the WABA and update the app's subscribed fields; `fields: []` disables callback
forwarding while events remain captured. Query strings and verification tokens are omitted from saved views and
request diagnostics. Re-enter the full URL, including its query, when changing it.

For Graph-compatible setup, first register the app, then subscribe the WABA:

```sh
curl -H 'Authorization: Bearer EMULATOR_TOKEN' -H 'Content-Type: application/json' \
  http://127.0.0.1:4590/v26.0/1000000000000001/subscriptions \
  -d '{"object":"whatsapp_business_account","callback_url":"http://127.0.0.1:3000/webhook","verify_token":"emulator-verify-token","fields":"messages"}'
curl -X POST -H 'Authorization: Bearer EMULATOR_TOKEN' \
  http://127.0.0.1:4590/v26.0/1000000000000101/subscribed_apps
```

WABA registration accepts `override_callback_uri` plus `verify_token`. Phone overrides
use `{"webhook_configuration":{"override_callback_uri":"...","verify_token":"..."}}`.
Message delivery selects **phone override → WABA override → app callback**. As on Meta,
overrides apply only to override-capable fields; template status updates and the other
implemented management fields always use the app callback.
Each capture requires its own field subscription as well as WABA activation. Graph registration
keeps app fields and WABA activation separate; deleting the WABA subscription disables
forwarding for new captures. The [Meta collection](https://www.postman.com/meta/whatsapp-business-platform/request/13382743-1293399e-36eb-47a3-8b15-4a0fe8f2a9c4)
provides the WABA override reference.

Every capture preserves its exact UTF-8 `body` and `X-Hub-Signature-256` HMAC-SHA256
header. Signature verification uses `PALOMAR_APP_SECRET`; do not reformat the body before
checking its signature. Signed POSTs contain no Graph authorization token.

A delivery run freezes its selected destination and signed payload. Configuration
changes apply to new captures and new redelivery runs; active runs keep their original routing. HTTP 2xx succeeds;
network errors, timeouts, HTTP 408/429, and 5xx retry with exponential backoff capped
at 30 seconds. Other HTTP statuses fail immediately; redirects are not followed.
Callback requests go directly to the destination; `HTTP_PROXY`, `HTTPS_PROXY`, and
system proxy settings are ignored for delivery and verification. Internal message
statuses remain monotonic, but independent callback/retry tasks can complete out of
order. Capacity pressure can omit a callback; the local journal records the outcome.
A rejected manual redelivery leaves the retained capture and attempts unchanged.
Attempts default to three total, with 500 ms initial backoff and a 3-second deadline.
CLI limits are 1–5 attempts, 1–10000 ms timeout, and 1–10000 ms initial backoff.
Verification responses are limited to 4 KiB. Each emulator allows 32 delivery runs and
8 simultaneous verifications. Excess captures become `queue_full` and remain available
for manual redelivery; no unbounded pending queue is created.

The portal shows `pending`, `sending`, `retrying`, `delivered`, or `failed`, plus
per-attempt status/error, destination, and duration. `no_endpoint` and `not_subscribed`
remain visible without making a POST. Each capture retains its last 16 attempts and
a cumulative count. Redelivery uses current routing/subscription settings with the
original body and signature, never creates another capture, and refuses concurrent
runs for the same capture. Receivers should deduplicate repeated message IDs.
Reset and shutdown cancel pending verification, delivery, and retry work. Eviction
from the 256-entry journal stops further retries; an already-sent request cannot be
recalled. Inbound media is supported. Typing activity is delivered through the local
live stream rather than a message webhook.

`sent` and `delivered` statuses carry Meta's per-message `pricing` object (`read` and
`failed` do not), without the `conversation` object that v24.0+ omits. Free-form
messages are `{"billable":false,"pricing_model":"PMP","type":"free_customer_service","category":"service"}`.
Templates are `billable: true` with `type: "regular"` and category `utility`, `marketing`,
or `marketing_lite` for Marketing Messages API sends. The emulator charges nothing,
so there are no free-tier counts or rate cards.

## Resumable uploads

Meta's [Resumable Upload API](https://developers.facebook.com/docs/graph-api/guides/upload)
issues the file handles that media template headers use as examples. Start a session on
the app, upload the bytes with a `file_offset` header, and use the returned handle:

```sh
curl -X POST -H 'Authorization: Bearer EMULATOR_TOKEN' \
  'http://127.0.0.1:4590/v26.0/1000000000000001/uploads?file_name=header.png&file_length=2048&file_type=image/png'
# {"id":"upload:session.0000000000000005"}
curl -X POST -H 'Authorization: OAuth EMULATOR_TOKEN' -H 'file_offset: 0' \
  --data-binary @header.png 'http://127.0.0.1:4590/v26.0/upload:session.0000000000000005'
# {"h":"4::handle.0000000000000006"}
```

`file_type` is `application/pdf`, `image/jpeg`, `image/jpg`, `image/png`, or `video/mp4`,
and `file_length` is 1 byte to 100 MiB. Steps 2 and 3 accept `OAuth` (Meta's examples)
or `Bearer` (as SDKs send) authorization; scoped WABA credentials cannot use these
app-level routes. `GET /upload:<id>` returns `{"id":…,"file_offset":n}` to resume from.
Meta documents only the completed `{"h":…}` response; a body that stops short keeps
the session open and returns the same offset object, and an offset other than the
bytes already received is rejected. Completed bytes must match `file_type` and its
media size limit; they are hashed and dropped, never stored or served. A failed
completion closes the session.

Resumable bodies share the two-upload concurrency limit with media uploads, and
hashing runs as tracked blocking work. Reset, checkpoint restore, and shutdown
cancel pending body reads; old requests cannot commit handles into the new state.
A body that sends nothing for 5 seconds (an emulator bound) is interrupted and fails,
releasing its upload slot; the bytes that arrived are kept, so `GET` reports the
offset to resume from.

At most 64 sessions stay open, and their declared lengths share the media storage
budget. Up to 128 handles are kept with file name, type, size and SHA-256, appear in
`/_palomar/state` under `uploads`, and survive checkpoints; open sessions and reset do
not. Meta documents no handle lifetime, so handles do not expire.

## Flows

Flow management supports `POST/GET /{waba}/flows`,
`GET/POST/DELETE /{flow}`, multipart `POST /{flow}/assets`, asset listing,
`POST /{flow}/publish`, and `POST /{flow}/deprecate`. It follows
[Meta's Flows API collection](https://www.postman.com/meta/whatsapp-business-platform/documentation/y5swede/moved-whatsapp-flows-api).
Records are WABA-owned; scoped credentials apply to metadata, assets, and downloads.
A rejected endpoint Flow publish returns 139002 with the specific reason (for
example, a screen missing from `routing_model`).

```sh
curl -H 'Authorization: Bearer EMULATOR_TOKEN' -H 'Content-Type: application/json' \
  http://127.0.0.1:4590/v26.0/1000000000000101/flows \
  -d '{"name":"Customer survey","categories":["SURVEY"]}'
curl -H 'Authorization: Bearer EMULATOR_TOKEN' \
  -F name=flow.json -F asset_type=FLOW_JSON -F 'file=@flow.json;type=application/json' \
  http://127.0.0.1:4590/v26.0/FLOW_ID/assets
curl -X POST -H 'Authorization: Bearer EMULATOR_TOKEN' \
  http://127.0.0.1:4590/v26.0/FLOW_ID/publish
```

New Flows and clones start as drafts. Draft metadata/assets can be edited; only
drafts can be deleted. A valid static draft can be published, then deprecated;
published/deprecated Flows are immutable in this initial subset. Clone a published
Flow with `clone_flow_id` to make an editable draft in the same WABA. Creation also
accepts inline `flow_json` and `publish:true`, as the pinned Pywa SDK sends them.
As in Meta's examples, creation and asset uploads return `success:true` once the
definition is saved, with any `validation_errors` beside it (`error_type`
`FLOW_JSON_ERROR`, plus `pointers` naming the failing path; syntax errors carry a
line and column instead). `publish:true` publishes only inline JSON without errors;
an invalid definition is saved as a draft. Lifecycle failures use `139001`–`139004`.
An empty `endpoint_uri` clears a draft's endpoint (Palomar's choice; Meta documents
no way to clear it). Collection paging supports `limit=1..100`, `after`/`before`
cursors with `next`/`previous` links, and field selection; links exclude access tokens.

Validation covers JSON syntax, basic version/screens/layout shape, unique screen
IDs, terminal screens, and navigation targets. It does **not** replace Meta's full
schema, version, or policy validation. Emulator bounds are 64 Flows, 256 KiB per
asset, 100 screens, and 4096 JSON nodes. Meta's `download_url` is a CDN link whose
authorization it does not document; Palomar's local URL requires the same
authorization as the Flow. Snapshots and live events carry each definition's size as
`asset_bytes`, not its text, plus a Palomar `asset_revision` that counts uploads
(`updated_at` has whole-second resolution) and restarts at 0 on restore so clients
know when to refetch. Checkpoints retain assets (under `flow_assets`) and
metadata; reset removes them. Flows prevent deletion of their owning WABA.

The account portal's **Flows** page provides creation, JSON editing, validation
errors, cloning, publishing, deprecation and draft deletion. Draft edits survive
navigation within this browser session. A local preview runs the supported static
form without sending messages. The send form always uses the saved definition.

Send an interactive message with `interactive.type:"flow"`, a text body, and
`action:{name:"flow",parameters:{flow_message_version:"3",flow_id:"FLOW_ID",
flow_cta:"Open form",flow_token:"optional-token",flow_action:"navigate",
flow_action_payload:{screen:"FIRST_SCREEN",data:{name:"Ana"}}}}`. As Meta documents,
the screen must be an entry screen (no navigate action, or route, leads to it) and
`data` is optional but must be a non-empty object, or one serialized as a string.
Without a payload, or without its `screen`, the first entry screen opens
(Meta's default is `FIRST_ENTRY_SCREEN`); a static Flow whose every screen is a
navigate target has no entry screen and cannot be sent. `flow_cta` is limited to the 30
characters Meta advises (an emulator bound). Parameters accept
`mode:"draft"` for draft testing; the default `"published"` requires a published
Flow. The Flow must belong to the sending number's WABA. `flow_name` can replace
`flow_id`; the name is resolved among the WABA's Flows in the requested mode, so a
deprecated original or a draft clone with the same name does not make a published
send ambiguous, but two published Flows with the same name do. Text headers and footers are supported. These
messages follow normal registration, blocking, service-window, fault and delivery
rules. Accepted messages freeze their definition and initial data, so later edits,
deletion or deprecation do not alter an invitation already sent.

The simulator opens delivered invitations as forms. Static forms use the local completion command
is `POST /_palomar/sessions/{user}/messages` with `type:"flow_completion"`,
`phone_number_id`, `context:{message_id:"OUTBOUND_ID"}`, and
`flow_completion:{steps:[{screen:"FIRST_SCREEN",form:{field:"value"}}]}`. Include
every visited screen through its terminal action. The server replays navigation,
validates fields and derives the result; clients cannot supply an arbitrary
completion payload. Normal signed inbound webhooks use `interactive.type:"nfm_reply"`
and `nfm_reply:{name:"flow",body:"Sent",response_json:"..."}`. `response_json` is a
JSON string containing the complete action's payload and `flow_token`, which is
`"unused"` (Meta's default) when the send omitted it. An invitation accepts one
completion; later completions are rejected and the invitation shows as completed.

Static previews and messages support text headings/subheadings/body/captions,
one-level Form wrappers, TextInput, TextArea, Dropdown, RadioButtonsGroup,
CheckboxGroup, OptIn, DatePicker and one Footer per screen with navigate/complete.
Only exact `${data.field}` and `${form.field}` references are interpreted; form
references are restricted to action payloads. Text renders as plain text. Required
fields, enabled choice membership, character/selection limits, basic email/numeric input,
and calendar dates/ranges are checked on completion. A blank (empty or
whitespace-only) answer leaves an optional text field unanswered; only its maximum
length applies. Component limits follow Meta's
components reference: text of 80 (heading, subheading), 4096 (body) and 409 (caption,
as Meta's table prints it) characters; labels of 20 (TextInput, TextArea, Dropdown),
30 (RadioButtonsGroup, CheckboxGroup), 40 (DatePicker), 120 (OptIn) and 35
(Footer); 1–20 choice options (Dropdown 1–200) with 30-character titles; at most
five OptIns per screen. TextInput answers default to 80 characters (`max-chars`) and
TextArea answers to 600 (`max-length`); Palomar bounds either limit at 4096, since
Meta states no maximum. Only TextInput takes `min-chars`, as in Meta's property
lists. Screen data declarations are advisory; this is a bounded
static subset of Meta's schema.
Messaging/preview bounds are 16 KiB per definition, 16 screens, 100 flattened
components per screen, 32 navigation steps and 8 KiB per data/form/result object.
Management still permits larger assets that cannot be sent in this subset.

Choice rows support Meta's pre-5.0 row properties `id`, `title`, optional
`description`, `metadata` and `enabled` ([components reference](https://developers.facebook.com/docs/whatsapp/flows/reference/components)).
Meta states no default for `enabled`; Palomar treats a missing value as true, as the
[Pywa DataSource contract](https://pywa.readthedocs.io/en/latest/content/flows/flow_json.html#pywa.types.flows.DataSource) does.
Radio/checkbox rows show details beneath the title; native dropdowns combine them
in the option text. Disabled choices remain visible but cannot be selected or
submitted, including through local control requests. Rows can come from exact data
references or inline arrays. Meta's row limits apply: the option counts above,
titles up to 30, descriptions up to 300 and metadata up to 20 characters. IDs are
unique, nonblank and bounded at 80 characters by Palomar, since Meta states no limit.
Optional text must be nonblank. All rows are validated before display, including
disabled rows. Images, alt text, colors (Flow JSON 5.0+) and row actions (6.0+) are outside this subset and rejected
instead of silently ignored. This tightens messaging/preview and checkpoint restore
validation for previously accepted rows using unsupported properties; management
still retains such draft assets.

Phone encryption setup and explicit endpoint diagnostics are also available:

```sh
curl -H 'Authorization: Bearer EMULATOR_TOKEN' \
  --data-urlencode business_public_key@public.pem \
  http://127.0.0.1:4590/v26.0/1000000000000201/whatsapp_business_encryption
curl -H 'Authorization: Bearer EMULATOR_TOKEN' \
  http://127.0.0.1:4590/v26.0/1000000000000201/whatsapp_business_encryption
curl -H 'Authorization: Bearer EMULATOR_TOKEN' -H 'Content-Type: application/json' \
  http://127.0.0.1:4590/_palomar/flows/FLOW_ID/exchange \
  -d '{"phone_number_id":"1000000000000201","request":{"version":"3.0","action":"ping"}}'
```

Register a 2048-bit RSA public key in SubjectPublicKeyInfo PEM format (`BEGIN PUBLIC
KEY`). The emulator never receives the endpoint's private key. GET returns the
registered key as Meta's flat object, `{"business_public_key":"…",
"business_public_key_signature_status":"VALID"}`, where `VALID` means local key
validation succeeded; with no key it returns `{}` (Meta documents no response for
that case). This is not Meta key attestation. Only 2048-bit keys are accepted, the
size Meta's encryption guide specifies. Keys are phone-owned, survive checkpoints, clear on reset,
and are excluded from live snapshots. Scoped credentials govern setup and reads.

Set the Flow's `endpoint_uri` through its Graph metadata API. Endpoints must use
HTTPS, as Meta requires. For local development, start Palomar with
`--allow-http-flow-endpoints` to also accept loopback HTTP endpoints (`localhost`,
IPv4/IPv6 loopback); without it they are rejected when set and when called.
Explicit `/_palomar/flows/{id}/exchange` requires a write credential for
the Flow and phone, which must share a WABA. Its `request` accepts data API `3.0`
with `ping`, `INIT`, `BACK` or `data_exchange`; interactive requests require a
`flow_token`. `data_exchange` requires a `screen`, except for error notifications
(`data.error`, which Meta sends only for INIT and data_exchange); INIT and BACK may
omit it, as Meta notes. Optional `data` is an
object of up to 8 KiB. The decrypted endpoint response is returned under `data` once
it meets Meta's documented answer: `{"data":{"status":"active"}}` for ping,
`{"data":{"acknowledged":true}}` for an error notification, and otherwise a
`screen` with a `data` object of up to 8 KiB, an optional `version` of 3.0 and no other
fields; `SUCCESS` must carry the request's `flow_token` in
`data.extension_message_response.params.flow_token`. These are the envelope rules
simulator forms apply, so a response that passes here has a shape forms accept. An HTTP 421 is reported, not retried; Meta's client would re-fetch the
public key and resend.
For example, INIT can use `{"version":"3.0","action":"INIT",
"flow_token":"test-run","data":{"name":"Ana"}}`.

Requests use fresh AES-128-GCM keys, 16-byte IVs, RSA-OAEP with SHA-256/MGF1-SHA-256,
and `X-Hub-Signature-256` over the exact encrypted JSON body. Responses must be plain
base64 ciphertext with the GCM tag appended, encrypted with the complemented IV.
Bounds are 16 KiB plaintext, 32 KiB encoded response, four pending exchanges, two
crypto workers (an answered exchange waits for one rather than failing) and a
ten-second HTTP deadline. Redirects and retries are disabled.
Reset/shutdown cancels exchanges; key/endpoint changes invalidate pending results.
Diagnostic bodies, AES material and decrypted results are not retained in journals
or checkpoints. Treat the returned JSON as endpoint output, not a validated form.

Endpoint-backed forms can now be published and sent in the supported component
subset. Add `data_api_version:"3.0"` and a `routing_model` to the definition,
configure `endpoint_uri`, and register a public key for the sending number.
Publishing requires a public key on one of the WABA's phone numbers, as Meta's
publishing checks do (error 139002 with Meta's message; Meta's error table gives this
check no code). It validates the local definition, including Meta's routing rules: the
model lists every screen, routes name existing screens, never their own screen, are forward-only (no A→B with B→A, and no
longer cycle), end at terminal screens (including targets with no routes of their own), leave an entry screen with no inbound route, and number at
most 10. Meta caps "branches" without defining them; Palomar counts routes. It makes
no endpoint health or Meta policy claim: Meta asks that a health check be implemented,
not that one pass at publish time. Endpoint sends require
a nonempty `flow_token`. Use `flow_action:"data_exchange"` with no
`flow_action_payload` to load the first screen through encrypted INIT, or use
`flow_action:"navigate"` with explicit screen/data. The portal includes public-key
setup, endpoint URL editing, a sample definition and both opening modes.

The simulator keeps each endpoint form on the server. Its local control is
`POST /_palomar/flow-messages/{outbound-message-id}` with `phone_number_id`, `wa_id`,
and `action:"open"`, `"submit"` or `"back"`. Open returns a `data` view containing
an opaque `session`, `revision`, `step`, `frame:{screen,data,form}`, `back` and
`complete`. Submit includes that session/revision and a `form` object; Back includes
the session/revision. Stale or simultaneous
steps are rejected. Validated Footer payloads drive local navigate/complete or
signed encrypted data_exchange. Endpoint responses must name a screen in the frozen
definition with renderable bounded data: INIT must open an entry screen, and
data_exchange must follow a declared route or refresh the current screen. Back restores prior fields and calls the
endpoint when the screen being left sets `refresh_on_back:true`; BACK names that
screen and must return the previous screen.

An endpoint may answer any data_exchange with
`{"screen":"SUCCESS","data":{"extension_message_response":{"params":
{"flow_token":"THE_OFFERED_TOKEN","answer":"value"}}}}`. The token must match
the invitation. The server derives the ordinary signed `nfm_reply` and records a
completion marker atomically with the inbound message, preventing duplicate
webhooks when the form is reopened or retried. Endpoint URLs are frozen privately
with accepted messages; editing, deleting or deprecating the source does not redirect
an existing invitation. Frozen URLs and completion markers survive checkpoints.

Active forms are transient: at most 32 instance-wide, with 30-minute idle expiry
and 32 successful steps per session. Failed or cancelled steps do not count as
steps, but every step attempt does, up to 64 per session, which bounds the endpoint
requests one form can send. They are excluded from snapshots/checkpoints;
reopening after restart starts from the invitation again, including INIT when
requested. Completed invitations remain completed after restart. Closing the dialog
cancels its browser requests, including a pending INIT; unfinished server work retains the existing network
deadline and releases its reservation on completion/cancellation. Reload is explicit
and no endpoint request is automatically retried; endpoints should use `flow_token`
for business-side idempotency if a user retries after a lost response. A failed step
keeps the form's revision, so the user can resubmit without reloading. If a finished
form's completion could not be delivered, opening it reports
`completion_pending:true` and only an explicit submit sends the `nfm_reply`. Blocked
users can finish endpoint forms as they can static ones; the completion is stored
without a webhook.

The renderer still supports the documented component subset and exact references.
Conditional visibility, component-level on-select exchange, arbitrary expressions,
additional data API versions and full JSON Schema validation remain pending. Local
preview uses example data; encrypted endpoint steps run from saved simulator
invitations. See the [Flows plan](docs/plans/flows.md) for details.

## Template management

Create a text template using Paloma's request shape:

```sh
curl -H 'Authorization: Bearer EMULATOR_TOKEN' -H 'Content-Type: application/json' \
  http://127.0.0.1:4590/v26.0/1000000000000101/message_templates \
  -d '{"name":"hello_world","language":"en_US","category":"UTILITY","components":[{"type":"BODY","text":"Hello {{1}}","example":{"body_text":[["Ana"]]}}]}'
```

Creation returns `id`, `status=PENDING`, and `category`. Names contain 1–512 lowercase
ASCII letters, digits, or underscores; each name/language pair must be unique.
Locale syntax accepts `en` or `en_US` forms without validating Meta's full language
catalog. Categories are `UTILITY` or `MARKETING`; Meta's lowercase spellings of
categories, component types, and the `TEXT` header format are also accepted and
stored in uppercase. A template requires one `BODY`
(up to 1,024 characters), with optional `HEADER` of `format=TEXT` and `FOOTER`
(up to 60 characters each). Components cannot repeat. Numbered variables must use
consecutive `{{1}}`, `{{2}}` positions: up to ten distinct body variables, one header
variable, none in footers. Repeated positions are supported; braces are reserved
for variables. Variable headers require `example.header_text`; bodies require
`example.body_text` with 1–10 rows. Each row must match the variable count, with
nonempty examples of at most 256 characters. Unsupported component fields are rejected.

As Meta documents, an invalid name, locale, or category fails with `#100`, and a
repeated name/language pair with `#100`, `error_subcode` 2388024, and the message
"Content in This Language Already Exists". `AUTHENTICATION` is a valid Meta category
that the emulator does not implement yet, so it fails with `#131009`. Component
errors still use `#131009`, since Meta documents only some of their codes.

Set `parameter_format` to `NAMED` (or `named`) for Meta's named variables; omitted
or `POSITIONAL` keeps numbered ones, and one template uses one format. Named
variables are lowercase letters and underscores, such as `{{first_name}}`, and
each name occurs once per component. Their examples use
`header_text_named_params` / `body_text_named_params` arrays of
`{"param_name":…,"example":…}` naming every variable once, in any order:

```sh
curl -H 'Authorization: Bearer EMULATOR_TOKEN' -H 'Content-Type: application/json' \
  http://127.0.0.1:4590/v26.0/1000000000000101/message_templates \
  -d '{"name":"order_confirmation","language":"en_US","category":"utility","parameter_format":"named","components":[{"type":"body","text":"Thank you, {{first_name}}! Your order number is {{order_number}}.","example":{"body_text_named_params":[{"param_name":"first_name","example":"Pablo"},{"param_name":"order_number","example":"860198-230332"}]}}]}'
```

Template reads always include `parameter_format`. An edit may change it; the
resulting components are validated against the new format before anything changes.

A `HEADER` may instead use `format` `IMAGE`, `VIDEO`, or `DOCUMENT` with no text and
`"example":{"header_handle":["<handle>"]}` naming one [resumable upload](#resumable-uploads)
of that type (JPEG or PNG, MP4, PDF), or `LOCATION` with no example. Meta's `GIF` format
belongs to the Marketing Messages API and is rejected. The handle is checked when the
template is created or edited.

An optional `BUTTONS` component holds 1–10 buttons, following Meta's component
reference: `QUICK_REPLY` (`text` ≤ 25), up to two `URL` (`text` ≤ 25, `url` ≤ 2000
with at most one variable, which must end the URL and needs a one-value `example`),
one `PHONE_NUMBER` (`text` ≤ 25, `phone_number` ≤ 20) and one `COPY_CODE`
(`example` ≤ 20). Quick replies must be grouped before or after all other buttons.
URL variables use the template's parameter format.

GET `/{waba}/message_templates` filters by `name` (substring), `language`, `category`,
and `status`. Forward cursor paging accepts `limit=1..100` (default 25) and `after`;
`paging.next` preserves filters and API version, uses the configured public origin,
and excludes access tokens. Supply authorization again when following it. Ordering
uses increasing IDs; paging is a live view, not a snapshot. `before` is not implemented.
Node and collection reads accept `fields`, always retaining `id`. Meta template fields
Palomar does not model (`message_send_ttl_seconds`, `quality_score`, `sub_category`, and
the others pinned Pywa requests) are omitted rather than rejected; unknown names still
fail. Graph reads report an unrejected template's `rejected_reason` as `NONE`.

POST `/{template-id}` accepts `category`, `parameter_format`, and/or a complete
replacement `components` array. Name and language are immutable. Edits retain the ID and return to `PENDING`.
DELETE `/{waba}/message_templates?name=hello_world` removes every language; add
`hsm_id=ID` to delete only one matching record. Storage is limited to 128 templates;
full storage returns HTTP 429. JSON and URL-encoded bodies work, with form components
encoded as a JSON array string. These shapes match [Paloma's template API](../paloma-v2/crates/paloma-graph/src/api/templates.rs).

Automatic review runs after `--template-review-delay-ms` (default 1,000 ms): names
ending `_reject` become `REJECTED`, `_pause` become `PAUSED`, and others become
`APPROVED`. `--no-auto-review-templates` leaves them pending for manual review.
The portal provides approve/reject/pause/disable actions, or use the local control:

```sh
curl -H 'Content-Type: application/json' \
  http://127.0.0.1:4590/_palomar/templates/TEMPLATE_ID/review \
  -d '{"status":"APPROVED"}'
```

Manual review may override any current status; repeating a decision is a no-op.
Rejections use the simulated reason `INVALID_FORMAT`. Review changes capture signed
`message_template_status_update` webhooks containing WABA ID/time, numeric template
ID, name, language, category, event, and reason. Subscribe to that field separately
from `messages` in the webhook panel or Graph subscription API. Existing delivery
bounds, retries, redelivery, and signing apply. Creation, edits, and deletion publish
live state events; only review decisions create template-status webhooks.

Review jobs share the 256-slot pending-work budget with message lifecycles. Rapid
edits/deletions may leave stale jobs until their deadlines; stale revisions and
removed records cannot change state or emit decisions. Reset/shutdown cancels review
jobs, and template IDs are not reused. Reset clears templates and review captures.

The portal edits text components and previews the first example row as escaped text;
unchanged body examples retain additional rows. Unsaved drafts survive status updates.
Management and sending support text components and buttons with positional or named
variables, and media or location headers. **Authentication templates, category reassignment,
quality/category update webhooks, and Meta policy/rate-limit simulation remain pending.**
The local workflow does not imply Meta approval; see the [template lifecycle reference](https://docs.aws.amazon.com/social-messaging/latest/userguide/managing-templates-console-detailed.html).

## Sending approved templates

The portal's **Send an approved template** form uses the template access token,
lets you choose the business number and recipient, and builds positional header/body
parameters. The preview is escaped text, and only approved templates can be selected.
API clients can send the same shape as Paloma and Meta's [template SDK example](https://whatsapp.github.io/WhatsApp-Nodejs-SDK/api-reference/messages/template/):

```sh
curl -H 'Authorization: Bearer EMULATOR_TOKEN' -H 'Content-Type: application/json' \
  http://127.0.0.1:4590/v26.0/1000000000000201/messages \
  -d '{"messaging_product":"whatsapp","to":"15551230001","type":"template","template":{"name":"hello_world","language":{"code":"en_US"},"components":[{"type":"body","parameters":[{"type":"text","text":"Ana"}]}]}}'
```

The exact name/language must identify an `APPROVED` template. Language policy may
be omitted or `deterministic`. Each lowercase `header`/`body` component may appear
once and must supply exactly the values for that component's numbered variables;
constant components need no send component, and templates with no variables may
omit `components` entirely. Header and body text variables take
`{"type":"text","text":…}`, Meta's `{"type":"currency","currency":{"fallback_value":…,"code":…,"amount_1000":…}}`
or `{"type":"date_time","date_time":{"fallback_value":…}}`. Palomar renders currency
and date-time values as their `fallback_value`, which a WhatsApp client shows when it
cannot localize them; `code` must be three uppercase letters (ISO 4217 form) and
`amount_1000` an integer, and the fallback follows the text parameter rules.
Named templates require `parameter_name` on every parameter and accept the values in
any order; positional templates reject `parameter_name`:

```sh
curl -H 'Authorization: Bearer EMULATOR_TOKEN' -H 'Content-Type: application/json' \
  http://127.0.0.1:4590/v26.0/1000000000000201/messages \
  -d '{"messaging_product":"whatsapp","to":"15551230001","type":"template","template":{"name":"order_confirmation","language":{"code":"en_US"},"components":[{"type":"body","parameters":[{"type":"text","parameter_name":"first_name","text":"Jessica"},{"type":"text","parameter_name":"order_number","text":"SKBUP2-4CPIG9"}]}]}}'
```
Examples saved during template creation never supply missing send parameters.

Text parameters contain 1–1,024 Unicode characters, cannot be whitespace-only,
and cannot contain control characters (including newline/tab). Rendered headers
are limited to 60 characters and bodies to 1,024; footers retain their saved text.
These are explicit emulator bounds, not a full implementation of Meta's varying
component limits. Substitution is nonrecursive: parameter text such as `{{2}}`,
`$&`, or HTML remains literal. JSON and URL-encoded template objects work.

Component types and button `sub_type`s may also be uppercase (`HEADER`, `BODY`,
`QUICK_REPLY`, `URL`, `COPY_CODE`), as pinned Pywa sends them.

Media and location headers require one header parameter of their own type:
`{"type":"image","image":{"id":…}}` with an uploaded media ID owned by the sending
number, or `{"image":{"link":"https://…"}}` (likewise `video` and `document`), and
`{"type":"location","location":{"latitude":…,"longitude":…,"name":…,"address":…}}`
with numeric or string coordinates. Latitude must be −90 to 90 and longitude −180
to 180; optional name/address values contain 1–1000 characters without control
characters (an emulator bound shared with location messages; Meta documents no
limit). Invalid locations fail with `132012` before accepting a message. Supply
exactly one of `id` or `link`. Links must be `http` or `https` and at most 2,048
characters (an emulator bound). Palomar downloads a linked header before sending, as
described in [Sending media by link](#sending-media-by-link). An optional
`filename` (as Pywa sends it) names documents and is ignored for images and videos.
A missing header parameter is `132000`; a parameter of the wrong type is `132012`.
Messages keep the resolved media, link, or location as `template.header_attachment`.

Button components are `{"type":"button","sub_type":…,"index":…,"parameters":[…]}`
with the zero-based position of a template button; `index` may be a number or a
numeric string, and each index occurs once. A `url` button ending in a variable
takes one `text` parameter (with `parameter_name` for named templates); the value
is inserted as sent, so percent-encode it as Meta requires. A `copy_code` button
requires `{"type":"coupon_code","coupon_code":…}` of at most 20 characters. A
`quick_reply` component is optional and takes one `{"type":"payload","payload":…}`
(1–1024 characters, an emulator bound); without one, the tap reports the label, as
in Meta's webhook example. Phone-number and fixed URL buttons take no component.
The quick-reply shape follows pinned Pywa, since Meta's pages show no example.

The simulator shows uploaded header media like a media message, a linked header as
its URL without loading it, and a location header as its place.
The simulator shows delivered template buttons: quick replies are tappable, `http`
and `https` URL buttons open in a new tab, and copy-code buttons copy the code. A
tap answers the template message with Meta's `button` webhook:
`{"type":"button","button":{"payload":…,"text":…},"context":{"from":…,"id":…}}`,
where `context.id` is the template message. The control API accepts the same tap as
`{"phone_number_id":…,"type":"button","button":{"payload":…,"text":…},"context":{"message_id":…}}`
on `POST /_palomar/sessions/{user}/messages`; it must match a quick reply of a
delivered or read template message in that conversation. URL, phone-number, and
copy-code taps send no webhook.

Failures use Graph envelopes: `132001` for missing/wrong-language/unapproved templates,
`132015` paused, `132016` disabled, `132000` parameter-count mismatch, `132012` parameter
format (including a missing, repeated, or unknown `parameter_name`, and a button
component whose index or `sub_type` does not match a template button), and `132005`
rendered size. A missing URL variable or coupon code is a `132000` count mismatch. These validation failures return HTTP 400 before
storing a message, creating a session, or consuming a fault rule. Existing registration,
blocking, capacity, auth, reply-context, and callback-data rules still apply.

Template lookup, approval validation, and rendering commit together at acceptance.
Stored messages retain their rendered body plus `template` metadata (ID, name,
language, category, rendered header/footer). Text messages retain their original
shape. Accepted instances continue unchanged after a definition is edited, paused,
or deleted; those actions affect future sends. Simulator bubbles display frozen
content even after the definition disappears.

Approved templates bypass optional 24-hour window enforcement, but do not open or
refresh a free-form service window. They use the same sent/delivered/read lifecycle,
offline queue, signed `messages` status webhooks, unknown-recipient failures, and
reset/shutdown cancellation as text. A template send does not create a template-status
webhook. Use `message_type:"template"` when creating fault rules for template sends;
text rules never consume template sends, and vice versa.

## Phone lifecycle and business profiles

The portal's **Business numbers** panel provides lifecycle controls and profile
editing. Seeded numbers start registered and verified with no two-step PIN, so
existing messaging examples work immediately. `POST /{phone}/register` requires
`messaging_product=whatsapp` and a six-digit string `pin`; the first registration
sets the PIN, subsequent registrations must match it. `POST /{phone}` with `pin`
replaces it. PINs are secret values excluded from snapshots, events, logs, and
Debug output. Update PINs and webhook overrides in separate requests.

```sh
curl -H 'Authorization: Bearer EMULATOR_TOKEN' -H 'Content-Type: application/json' \
  http://127.0.0.1:4590/v26.0/1000000000000201/register \
  -d '{"messaging_product":"whatsapp","pin":"654321"}'
curl -H 'Authorization: Bearer EMULATOR_TOKEN' -H 'Content-Type: application/json' \
  http://127.0.0.1:4590/v26.0/1000000000000201/whatsapp_business_profile \
  -d '{"messaging_product":"whatsapp","about":"Hello from Palomar","websites":["https://example.com"],"vertical":"RETAIL"}'
```

Deregistration is idempotent and retains the PIN and verification state. New send,
inbound, and read actions fail with Graph code `133010` until registered again;
previously accepted deliveries continue. Verification is a local simulation:
`request_code` accepts `code_method=SMS|VOICE` and `language=en` (or a locale such
as `en_US`). No call or SMS is sent. It creates a ten-minute challenge; `verify_code`
requires the string `123456`, succeeds once, and rejects the exact expiry boundary.
A pending challenge must be verified before registration. Requesting verification
does not deregister an active number. Reset restores the seeded lifecycle and profile.

Profile GET returns `{"data":[{...}]}` and supports comma-separated `fields`, including
Paloma's complete profile field set. POST requires `messaging_product=whatsapp`;
omitted fields are retained and the full patch is validated before committing.
Bounds are 1–139 characters for `about`, 256 for address/description, 128 for email,
and two HTTP(S) website URLs of at most 256 characters each without credentials.
Empty address/description/email and `websites=[]` clear those fields. JSON and
URL-encoded requests work; form `websites` must be a JSON array string. Email
validation is intentionally basic. Categories follow Meta's business vertical enum.
Profile picture handles/URLs cannot be updated until resumable uploads are implemented.
The limits use [Meta's v23 OpenAPI profile schema](https://github.com/facebook/openapi/blob/main/business-messaging-api_v23.0.yaml).

Phone node reads retain their original default fields. Explicit `fields` additionally
expose `status`, `code_verification_status`, `quality_rating`, `name_status`,
`whatsapp_business_manager_messaging_limit` (and the deprecated `messaging_limit_tier`),
`health_status`, `webhook_configuration`, `throughput`, and `platform_type`. The same
fields work on `GET /{waba}/phone_numbers`, and an unknown field fails either read.
`webhook_configuration` lists only the configured `phone_number`,
`whatsapp_business_account`, and `application` callbacks. Registration and verification
are stateful; quality, approval, limit, health (always `AVAILABLE`, with phone, WABA,
business, and app entities), and throughput are fixed emulator values.

### Display names and search visibility

`POST /{phone}` takes any of `pin`, `new_display_name` and `search_visibility`, alone
or together; a request with none of them fails. A new display name (2 to 75 characters)
waits for review: `new_display_name` and `new_name_status` (`PENDING_REVIEW`) become
readable phone fields, and Meta omits both until a change is requested. Meta reviews
names; in Palomar you approve or decline them from **Business numbers → Display name
and search**, or with `POST /_palomar/phone_numbers/{phone}/name_review` and
`{"decision":"APPROVED"}` or `{"decision":"REJECTED","rejection_reason":"NAME_NOT_CONSISTENT"}`
(any of Meta's documented reasons). An approval replaces `verified_name`, and either
outcome sends a `phone_number_name_update` webhook to the app callback, following
[Meta's display name guide](https://developers.facebook.com/documentation/business-messaging/whatsapp/display-names)
and [webhook reference](https://developers.facebook.com/documentation/business-messaging/whatsapp/webhooks/reference/phone_number_name_update).
`search_visibility` accepts Meta's documented `VISIBLE` and `HIDDEN` and is kept in the
local snapshot. Meta documents it as writable only, so it is not a readable phone
field.

WABA reads keep `id` and `name` by default. Explicit `fields` also expose `timezone_id`
(`"1"`), a stable `message_template_namespace`, `account_review_status` (`APPROVED`),
`business_verification_status` (`verified`), `whatsapp_business_manager_messaging_limit`,
and `health_status`. `GET /{waba}/subscribed_apps` returns a WABA override as
`override_callback_uri` beside `whatsapp_business_api_data`.
Local snapshots expose `phone_settings` without PIN values; `phone_changed` events
update lifecycle and profile controls. The profile editor saves only edited fields
and retains unsaved edits when unrelated live updates arrive.

## Conversational automation

`POST /{phone}/conversational_automation` configures a number's
[conversational components](https://developers.facebook.com/documentation/business-messaging/whatsapp/business-phone-numbers/conversational-components):
`enable_welcome_message` (boolean), `prompts` (ice breakers, a list of strings), and
`commands` (a list of `{"command_name","command_description"}`). It returns
`{"success":true}`. Fields may be sent as JSON, form fields, or query parameters
holding JSON. Each request changes only the fields it names, and an empty list clears
that list. A request naming none of them is rejected.

```sh
curl -H 'Authorization: Bearer EMULATOR_TOKEN' -H 'Content-Type: application/json' \
  http://127.0.0.1:4590/v26.0/1000000000000201/conversational_automation \
  -d '{"prompts":["Book a flight"],"commands":[{"command_name":"hotel","command_description":"Book hotel"}]}'
curl -H 'Authorization: Bearer EMULATOR_TOKEN' \
  'http://127.0.0.1:4590/v26.0/1000000000000201?fields=conversational_automation'
```

Meta's limits apply: up to 4 ice breakers of at most 80 characters, up to 30 commands
with names of at most 32 characters and hints of at most 256, unique command names,
and no emojis. A breach fails with Graph code `100`, and nothing changes. The phone
node returns `conversational_automation` with all three fields, using `false` and empty
lists when nothing is set. The setting survives restarts with `--persist`.

In the portal, **Ice breakers and commands** on each business number edits all three.
In the simulator, a chat with no messages shows the ice breakers as buttons. Tapping
one sends its text as a normal text message, so the `messages` webhook is a plain
`text` message, as Meta documents. A chat opened from a QR or `wa.me` link with
pre-filled text hides the ice breakers, as WhatsApp does. Typing `/` lists the commands, narrowed as you
type; choosing one fills in `/name ` for you to finish and send.

The welcome-message toggle is saved and read back, but Palomar sends no webhook when a
user opens a chat: Meta's current docs don't describe that payload.

## Blocking and QR previews

Block-list POST/DELETE use Paloma's request shape:
`{"messaging_product":"whatsapp","block_users":[{"user":"+15551230001"}]}`.
IDs are normalized to digits and deduplicated. Each request accepts 1–100 users,
with at most 1,024 blocked users per phone. Batches validate atomically; partial
Meta-style success/failure results are not simulated. Repeated block/unblock is
idempotent. Entries may name a user by BSUID with `{"user_id":"US.…"}` instead; `user`
wins when both are present, and the response echoes `user_id` rather than `wa_id`.
GET returns `data` entries containing `messaging_product`, `wa_id`, and `user_id`.

New sends to blocked users fail with `131026`; pending messages fail when their
next lifecycle step evaluates the block. Already terminal messages remain unchanged.
Blocked inbound messages appear locally without webhook capture or a service-window
refresh. Unblocking affects future actions and never replays suppressed messages.
Block lists survive deregistration and are cleared on reset.

QR POST uses `{"prefilled_message":"Hello"}` to create or additionally `code` to
update a record. Messages support at most 140 characters. GET lists newest first,
optionally filters by `code`, and DELETE requires `code`; individual GET/DELETE
routes are also supported. At most 64 records exist per emulator. Deleting or resetting
invalidates preview links, and IDs are never reused within the process.

Codes use Meta's 14-character uppercase alphanumeric format, and `deep_link_url` is
Meta's `https://wa.me/message/CODE` link. To preview a code locally, open
`/simulator?qr=CODE` (the portal's QR links do this): the saved message loads into
simulated users' composers, and the user must click send. This is QR metadata management and a local preview flow: **PNG/SVG QR image
rendering is not implemented**. Image generation/field requests return an explicit
Graph error. List pagination remains pending; block-list/QR paging parameters are rejected rather than ignored.

## Media library

The portal supports file upload, download, and deletion. API equivalents:

```sh
curl -H 'Authorization: Bearer EMULATOR_TOKEN' \
  -F messaging_product=whatsapp -F 'file=@examples/sample.txt;type=text/plain' \
  http://127.0.0.1:4590/v26.0/1000000000000201/media
# Use the returned id:
curl -H 'Authorization: Bearer EMULATOR_TOKEN' \
  http://127.0.0.1:4590/v26.0/MEDIA_ID
# Fetch the returned url with the same Authorization header for the original bytes.
curl -X DELETE -H 'Authorization: Bearer EMULATOR_TOKEN' \
  http://127.0.0.1:4590/v26.0/MEDIA_ID
```

Upload requires `messaging_product=whatsapp` and exactly one `file` with a filename.
Specify its Content-Type or a `type` field; concrete declarations must agree.
Media IDs are numeric strings, as Meta's are; checkpoints from older versions keep their
`media.palomar.*` IDs.
Metadata returns `id`, `messaging_product`, `url`, `mime_type`, hexadecimal `sha256`,
and numeric `file_size`. GET supports `fields`; GET/DELETE optionally check
`phone_number_id` ownership. Download URLs expire after five minutes and still
require token authentication. Retrieve metadata again to refresh an expired URL.
Downloads preserve bytes and use attachment/no-store/nosniff headers.

| Formats | File limit |
|---|---|
| JPEG, PNG | 5 MiB |
| WebP static / animated | 100 / 500 KiB |
| AAC, AMR, MP3, MP4 audio, Ogg Opus; MP4 and 3GPP video | 16 MiB |
| UTF-8 plain text, PDF, Word, Excel, PowerPoint (legacy and OpenXML) | 100 MiB |

These limits follow the [supported media families](https://docs.aws.amazon.com/social-messaging/latest/userguide/supported-media-types.html).
Palomar checks basic signatures, UTF-8 text, and an Ogg Opus marker. It does not
fully decode containers, validate codecs, or enforce sticker dimensions. Signature
fixtures deliberately exercise this subset; acceptance does not prove Meta acceptance.
Outbound messages support uploaded IDs as described below. Inbound media, external
URL fetching and Range requests are not implemented yet. Opt-in checkpoints retain media files across restarts (see Persistence).

Storage is in memory: at most 128 files and 128 MiB total by default. Configure
`--media-store-bytes` between 1 byte and 512 MiB. Full storage returns HTTP 429;
delete files or reset state to recover. At most two uploads are processed at once,
with a 100 MiB plus 64 KiB multipart envelope and the usual 30-second request deadline.
Reset cancels pending uploads and clears files; IDs are not reused within a process.
Snapshots, `GET /_palomar/media`, and live events contain metadata only.

The isolated multipart decoder accepts browser FormData and curl's one-file subset:
CRLF framing, up to eight parts, 8 KiB headers and scalar fields, no duplicate fields,
transfer encodings, preamble, epilogue, or nested multipart. It is not a general
multipart implementation; replacing it with `multer` remains a follow-up when that
dependency is available. Malformed bodies return Graph error envelopes.

Absolute download URLs use the configured listener origin, never the request Host
header. For reverse proxies, set `PALOMAR_PUBLIC_URL=https://emulator.example`
(an HTTP(S) origin without credentials, paths, queries, or fragments). Wildcard
listeners use loopback in generated URLs unless overridden. The portal downloads
through its same-origin API/proxy path and keeps tokens out of URLs.

## Sending uploaded media

The portal's **Media library → Send uploaded media** form selects an uploaded file,
its owning business number, and a recipient. Captions are available for image,
video, and document messages; only documents accept a filename override.
API clients use Paloma's media envelope and Meta's [uploaded media ID shape](https://whatsapp.github.io/WhatsApp-Nodejs-SDK/api-reference/messages/document/):

```sh
curl -H 'Authorization: Bearer EMULATOR_TOKEN' -H 'Content-Type: application/json' \
  http://127.0.0.1:4590/v26.0/1000000000000201/messages \
  -d '{"messaging_product":"whatsapp","to":"15551230001","type":"document","document":{"id":"MEDIA_ID","caption":"Your document","filename":"report.txt"}}'
```

Use `type=image|document|audio|video|sticker` with a matching object. The uploaded ID
must exist and belong to the sending phone. JPEG/PNG map to image, WebP to sticker,
audio/video MIME families to their corresponding types, and the supported text/PDF/
Office formats to document. MIME/type mismatches fail before accepting a message.
Captions fit 1,024 characters (empty captions are allowed), with newline/tab allowed.
Audio/sticker captions are rejected. Document filenames fit 1–255 bytes without
path separators or control characters; otherwise the upload filename is retained.
A send names exactly one of `id` or `link` (see below); unknown media fields are rejected. JSON
and URL-encoded media objects are supported. Invalid references/options return
Graph `131009` before message/session creation or fault consumption.

Media sends share auth, registration, blocking, reply context, callback data,
capacity limits, offline delivery, read receipts, and signed `messages` status
webhooks with text. They use the free-form service window when enforcement is on;
sending media does not open that window. Fault rules match the exact media kind.

Acceptance atomically snapshots attachment ID, kind, filename, MIME, SHA-256, size,
and caption. Snapshots/live events contain metadata only; file bytes remain solely
in the budgeted media store. **Deleting an uploaded file frees its storage and makes
attachments unavailable for preview/download, including in pending messages.**
Already accepted messages still complete their lifecycle and retain metadata/captions;
new sends using the deleted ID fail. Reset clears both messages and files.

Simulator attachment cards escape captions and filenames. Use **Attachment access
token** for strict-mode credentials; it defaults to `EMULATOR_TOKEN` and stays in
memory. Previews load only after a click, using authenticated metadata retrieval and
a fresh signed URL through the local API/proxy. Tokens never enter URLs. One global
attachment preview is active at a time; closing/switching it, changing credentials,
filtering it out, or deleting the file aborts pending reads and revokes its object URL.
Images/stickers use image elements; audio/video use native controls; documents offer
an explicit download rather than inline HTML/PDF rendering. Unsupported codecs show
browser errors and remain downloadable. Image/video codec validation still has the
upload limitations above, and downloads may load the full file (up to 100 MiB).

## Sending media by link

Business sends of `image`, `document`, `audio`, `video` and `sticker` messages, template
media headers, and CTA URL media headers accept a hosted `link` instead of an uploaded
`id`, following Meta's [image message](https://developers.facebook.com/documentation/business-messaging/whatsapp/messages/image-messages)
and sibling pages. The **Media library → Send media from a link** form sends one from the
portal.

```sh
curl -H 'Authorization: Bearer EMULATOR_TOKEN' -H 'Content-Type: application/json' \
  http://127.0.0.1:4590/v26.0/1000000000000201/messages \
  -d '{"messaging_product":"whatsapp","to":"15551230001","type":"image","image":{"link":"https://example.com/aloe.png","caption":"Aloe"}}'
```

Links must be `http` or `https`, without credentials, and at most 2,048 characters
(an emulator bound); a malformed link, or both `id` and `link`, fails with `131009`
before the message is accepted. Like Meta, Palomar accepts the send and downloads the
file before sending it, during the configured sent delay. The download is bounded
(20 seconds, 5 redirects, 100 MB, four at a time) and checked with the upload rules:
the response's `Content-Type` (or the link's extension when it is missing or
`application/octet-stream`) must suit the message type, and the bytes must match that
format and its size limit. If the download fails or the file doesn't fit, the message
fails with a `messages` status webhook carrying `131053` ("Media upload error"), with
the reason in `error_data.details`, for example `The media link returned HTTP 404.`.
On success a media message records the file's MIME type, SHA-256 and size; the bytes
are not stored, and `id` stays empty. A document without a `filename` takes the last
segment of the link's path. The simulator previews linked media straight from its link
and shows the host it came from. Links to `localhost` work, so a local file server can
host test media.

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

## Live updates

The initial transport is SSE rather than the planned WebSocket endpoint. It supports
current server-to-browser events without additional WebSocket dependencies.
WebSocket remains pending; `/_palomar/ws` is not implemented. The portal currently
uses semantic React components; adoption of the planned OpenUI system is part of M6.

Every connection starts with a `snapshot` event containing resources, settings, and
recent requests, messages, and captured webhooks. Subsequent `request_recorded`,
`state_reset`, `message_changed`, `session_changed`, `webhook_recorded`,
`webhook_updated`, `subscriptions_changed`, `faults_changed`, `media_stored`,
`media_deleted`, `phone_changed`, `blocklist_changed`, `qr_changed`,
`qr_deleted`, `template_changed`, and `template_deleted` events have increasing IDs. The queue retains 128 events and allows 32 simultaneous streams per emulator.
Slow consumers receive a new snapshot with a positive `missed_events` count and then
resume from its sequence. Reconnect always sends fresh state, even if the browser
supplies `Last-Event-ID`; this is not a durable event replay API.

Heartbeats run every 15 seconds, and browsers retry disconnected streams after
1.5 seconds. Both UIs show connection loss and retain the previous view while
reconnecting. Shutdown cancels live streams before draining HTTP connections.

## One user's chat

Each simulated user has a link of its own that opens just their WhatsApp, without the
portal or the simulator's controls:

```text
/simulator/users/15551230001
/simulator/users/15551230001?waba=1000000000000101&phone=1000000000000201&view=mobile
```

- `waba` picks the account whose business numbers appear in the chat list. Without it the
  chat opens the QR's owning account when `qr` is set, otherwise the account the user
  talked to last, or the default account. A missing explicit account shows an unavailable
  state instead of opening another account.
- `phone` opens that number's chat; choosing a chat updates the link.
- `view=web` shows a WhatsApp Web style browser view, with the chat list beside the
  conversation. `view=mobile` shows the full-screen phone. Without it the view follows the
  window width, and the Browser/Mobile switch changes it.
- `qr=CODE` works as in the simulator, prefilling the QR link's message only in its
  owning number's chat. Switching views or chats preserves the QR parameter.

The bar above the chat switches account and view and takes the user online or offline.
In the simulator, **Open in its own window** and **Copy link** on each phone give the
link. The page uses the same live connection as the portal, so it shows only this user,
but it does not hide other users' data.


Create a simulated user with `POST /_palomar/sessions` and
`{"wa_id":"+15551230003","name":"Carla","online":true}`. IDs normalize to digits;
`online` defaults to true. Names contain 1–80 characters. Duplicate IDs are rejected,
and the 128-user budget includes automatically created users. Use
`PATCH /_palomar/sessions/{wa_id}` with either `{"name":"New name"}` or
`{"online":false}`; update these independently. `DELETE` retains conversation history,
clears service windows, and rejects deletion while outbound messages are accepted or
sent. Bring an offline user online and let pending delivery finish before deletion.
Open **Manage simulated users** in the simulator for create, rename, and delete controls.

`POST /_palomar/phone_numbers` accepts a digits-only (optional `+`) number in
`display_phone_number` and a 1–100-character `verified_name`. The emulator generates
a numeric ID, rejects duplicate numbers, and allows 1024 business numbers. New numbers
start deregistered with no PIN; register them through the existing Graph lifecycle.
They appear immediately in portal controls, Graph WABA reads, and simulator selectors.
Reset restores the original seed.

## Multiple businesses, WABAs, and account navigation

Open `/portal/accounts` to create, rename, or select a WABA. The original WABA
`1000000000000101`, app, catalog, and phone IDs remain stable. Create business owners
on the same page and select one when creating a WABA.
Omitted `business_id` still targets the seed business `1000000000000000`. Up to
1024 businesses and 1024 WABAs share the existing global phone, media, history, and job
budgets. Additional apps are not implemented; scoped local credentials are described below. Local controls
and SSE remain instance-admin tooling;
account selection does not grant tenant authorization.

```sh
curl -X POST http://127.0.0.1:4590/_palomar/wabas \
  -H 'Content-Type: application/json' -d '{"name":"Store North"}'
```

To create an additional owner, `POST /_palomar/businesses` with `{"name":"North Group"}`,
then pass its `data.id` as `business_id` in WABA creation. Business names use the same
1–100-character validation as WABAs. Rename with `PATCH /_palomar/businesses/{id}`
and `{"name":"New name"}`. Only `name` is accepted for business creation/rename.
`DELETE /_palomar/businesses/{id}` rejects the original business and any business
with WABAs or catalogs. Ownership transfers and cascading deletes are not supported.
Business controls appear as instance-wide requests; SSE publishes business changes.
Checkpoint version 2 already stores multiple businesses; no new migration is needed.

Pass the WABA creation response’s `data.id` as `waba_id` when creating a phone or configuring a WABA
callback through `PUT /_palomar/webhook`. Phone overrides derive ownership from
`phone_number_id`; an explicit mismatching `waba_id` is rejected. Omitted phone
creation ownership targets the original seed. Each WABA has independent subscription
activation and overrides; the app callback and subscribed fields remain shared.
Template names/languages can repeat across WABAs, and sends resolve from the sending
phone's owner. Media, replies, reactions, and service windows remain phone-specific.

Account fault rules accept `waba_id`; omission creates an instance-wide rule.
`GET/DELETE /_palomar/faults?waba_id=ID` operates on that account's rules. A specific
rule deletion can include the same query guard. Settings and reset affect the entire
instance. Deletion permits only an empty nondefault WABA without resources, retained
activity, configured callbacks/subscriptions, or scoped faults; it never cascades.

Portal routes use `/portal/wabas/:id/overview` with sibling `phones`, `templates`,
`media`, `webhooks`, `messages`, `api-log`, and `faults` pages. Settings live at
`/portal/settings`. Account context survives navigation, refresh, and back/forward;
unknown accounts display an unavailable state. The portal uses a persistent left
sidebar, grouped into account tools, diagnostics, and instance controls. At narrow
widths, a Menu button expands navigation above the content; Escape closes it and
returns focus, and selecting a page closes it and focuses the content. A skip link
provides direct keyboard access to the page. Press `/` or `Ctrl+K` (`⌘K` on a Mac)
anywhere in the portal to jump to the active-WABA switcher in the top bar: with more
than 8 WABAs it opens **Find** with its search box focused, and with more than 12 it
focuses the searchable switcher, which opens its list. The shortcut does nothing while
you type in a field or a dialog is open. A small `/` key next to the switcher (on wide
screens) names it, with the same hint for screen readers. The simulator selects business numbers
across WABAs and labels their owners. Conversation drafts are keyed by phone/user;
template drafts by WABA/resource. Both stores retain at most 128 drafts in browser
memory, prune removed resources, and guard against stale submission completions.

The simulator phone screens follow a WhatsApp-style conversation layout: user identity
and emulator controls outside the screen, a green business header, incoming white and
outgoing green bubbles, timestamps/date separators from real message records, delivery
ticks, and a rounded text composer. The back arrow opens the business chat list;
selecting a business preserves each phone/user draft. The attachment icon opens a file
picker and sends the chosen file as the user; the tools below the screen still send an
already uploaded file with a caption. Locations, contacts, online/offline,
and explicit read controls remain available as simulator tools. Preview resources are
released when switching conversations. Business typing appears as a conversation-scoped
bubble; calling controls remain planned.

## Load a large instance

`scripts/seed-scale.mjs` fills a running server so the portal and simulator can be tried
at scale. By default it creates 500 businesses, 500 WABAs (spread over the businesses),
500 registered business numbers (spread over the WABAs), and 500 simulated users:

```sh
node scripts/seed-scale.mjs                      # 500 of each
node scripts/seed-scale.mjs --messages 400       # plus 400 user/business exchanges
node scripts/seed-scale.mjs --reset --wabas 50 --phones 100 --users 200
node scripts/seed-scale.mjs --help
```

It talks to `$PALOMAR_URL` or `http://127.0.0.1:4590` (`--url` overrides) and uses
`EMULATOR_TOKEN` for Graph calls (`--token`). Names and numbers are deterministic, so a
rerun only adds what is missing; `--messages` always adds new exchanges. The instance
holds up to 1024 businesses, WABAs, business numbers, and simulated users, and keeps the
newest 1024 messages. Start the server with `--persist <file>` to keep the result.

The portal and simulator stay usable at that size. Account, business-number, and user
fields become type-to-filter pickers above 12 entries, and the account, business,
simulated-user, and chat lists show 50 entries at a time with a filter. The simulator
shows users side by side only while 8 or fewer are listed; search narrows the list.
An account with more than 5 business numbers lists them in a searchable table on
**Phone numbers**, where **Manage** opens one number's settings; the overview shows the
first 3 phone number IDs and links to the full list.

## WABA-scoped local credentials

Open `/portal/settings` to issue a token, select its WABA, and choose **Read only**
or **Read and write**. Enable strict authentication in runtime settings to require
configured or issued credentials. Lenient mode deliberately retains arbitrary-token
admin access, so callers can bypass scope by using a nonreserved token.

```sh
curl -X POST http://127.0.0.1:4590/_palomar/credentials \
  -H 'Content-Type: application/json' \
  -d '{"name":"SDK client","waba_id":"1000000000000101","access":"read_only"}'
```

Creation returns `data` metadata and an `access_token` exactly once. Copy it into the
client's Bearer header. `GET /_palomar/credentials` returns metadata only;
`DELETE /_palomar/credentials/{id}` revokes a credential. The instance permits
64 active credentials, with validated 1–100-character names. Ownership and access
cannot be edited; revoke and reissue instead. The UI keeps the new token only in
memory until dismissal/navigation and guards against stale metadata responses.

Scoped tokens allow only the selected WABA and its phones, templates, media, and
QR records. Read-only permits supported GET/HEAD requests; read/write also permits
implemented mutations. Shared app, business, and catalog nodes require admin access.
Signed media downloads still require access to their owning phone. Invalid/revoked
tokens return HTTP 401/code 190; scope/access denials return HTTP 403/code 200.
Revocation affects subsequent authorization checks; already authorized work may finish.

Tokens contain 256 bits of OS randomness. Only SHA-256 digests and metadata are kept
server-side; secrets never enter snapshots, SSE, request logs, or checkpoints.
Restart, global reset, and successful checkpoint restore invalidate issued tokens.
Deleting an empty WABA revokes its tokens. Local controls and SSE remain unauthenticated
instance-admin endpoints: these credentials model Graph client access in strict mode,
and do not make the local administration surface suitable for tenant hosting.

## Structured messages and inbound attachments

Graph sends and `POST /_palomar/sessions/{wa_id}/messages` now accept `location`
and `contacts` alongside text and uploaded-ID media. Inbound actions use the optional
`phone_number_id` (seeded phone by default), require an online session and registered
business number, and support reply context. Business templates and callback data are
rejected for inbound messages. Unblocked inbound messages open the service window;
blocked messages remain local without a webhook or window refresh.

Location payloads require finite latitude (−90…90) and longitude (−180…180), as
numbers or numeric strings; optional name/address labels allow 1–1000 characters.
Contact messages accept 1–10 cards with a formatted name and a name component,
optional phone/email/address/URL lists (up to 10 each), organization, and a valid
`YYYY-MM-DD` birthday. Text fields are bounded; unknown fields are rejected. This
emulator limits contact URLs to HTTP(S) and renders them as text without fetching.
These payload shapes follow Meta's archived
[location](https://whatsapp.github.io/WhatsApp-Nodejs-SDK/api-reference/messages/location/)
and [contacts](https://whatsapp.github.io/WhatsApp-Nodejs-SDK/api-reference/messages/contacts/)
SDK references; emulator bounds are intentionally explicit.

```json
{"messaging_product":"whatsapp","to":"15551230001","type":"location","location":{"latitude":19.4326,"longitude":-99.1332,"name":"Centro"}}
```

Inbound media uses an uploaded ID owned by the receiving business number. The
simulator's paperclip stores a local file through `POST /_palomar/media` and sends it;
the same size and format checks as Graph uploads apply, and the file counts toward the
media budget. No file is fetched from an external URL.
Signed webhook attachments contain `id`, `mime_type`, and `sha256`, captions where
supported, document filenames, and `animated:false` for the supported static sticker
simulation. Bots retrieve fresh metadata and signed download URLs through Graph.
Media deletion does not change previously captured webhook bytes or frozen messages.
The portal and simulator also include location and basic contact-card composers.

## Reply buttons and lists

Send `type:"interactive"` with a button or list `interactive` object. Text body is
required (1–1024 characters); optional text headers/footers allow 1–60 characters.
Button messages support 1–3 `type:"reply"` buttons with unique IDs (up to 256
characters) and titles (up to 20). List messages support at most 10 total rows across
nonempty sections; multiple sections require titles. Row IDs allow 200 characters,
titles 24, and optional descriptions 72. List button labels allow 20 characters.
Unknown or mismatched action fields, duplicate IDs, media headers on buttons/lists, and
unsupported interactive families are rejected before acceptance. These sends use the normal
free-form window, faults, offline queue, and monotonic status lifecycle.

The portal builds basic buttons/lists; the simulator renders their header/footer
and selectable choices. Choosing one sends `button_reply` or `list_reply` through
the inbound control endpoint with `context.message_id`. The server verifies that
the parent is a retained, delivered/read outbound message in the same conversation,
and that the reply type, ID, title, and optional description match a frozen choice.
The signed webhook contains `type:"interactive"`, the choice payload, and reply
context. Offline users cannot select choices. Repeated selections create new inbound
messages; no reply is sent merely by opening a list. The shape follows Meta's
[interactive message reference](https://whatsapp.github.io/WhatsApp-Nodejs-SDK/api-reference/messages/interactive/).

## CTA URL buttons and location requests

`type:"cta_url"` follows Meta's [CTA URL messages](https://developers.facebook.com/docs/whatsapp/cloud-api/messages/interactive-cta-url-messages):
a body of 1–1024 characters, an optional footer of 1–60, an optional header, and
`"action":{"name":"cta_url","parameters":{"display_text":…,"url":…}}` with button text
of 1–20 characters and an `http` or `https` URL (at most 2,048 characters, an emulator
bound). The header is text (1–60 characters) or one `image`, `video`, or `document`
with exactly one of a public `link` (Meta's documented form, downloaded before sending) or an
uploaded media `id` owned by the sending number, as SDKs such as Pywa send it. The
simulator opens the URL in a new tab and names a media header without loading it.
Meta documents no webhook for the tap, so none is sent.

`type:"location_request_message"` follows Meta's [location request messages](https://developers.facebook.com/documentation/business-messaging/whatsapp/messages/location-request-messages):
only a body of 1–1024 characters and `"action":{"name":"send_location"}`; headers and
footers are rejected. The simulator shows a location form under the request. Sharing
sends an inbound `location` message whose webhook carries `context` with the business
number and the request's message ID, as in Meta's example. The control API accepts the
same answer as `{"type":"location","location":{…},"context":{"message_id":…}}`.
Both use the normal window, faults (`message_type:"interactive"`), offline queue, and
status lifecycle.

## Quoted replies and reactions

Open **Message actions → Reply** on a simulator bubble to select a text reply.
The composer displays the quoted message, preserves its draft/selection on failure,
and clears selection after success or a business-number switch. **Cancel reply**
keeps the draft. A selected message that disappears blocks submission until the
selection is cancelled; no unquoted fallback is sent. Received replies render the
original author and an escaped preview, with an unavailable marker for missing history.
Webhook `context.from` identifies the original sender, including replies to the user's
own messages.

Both Graph sends and inbound simulator controls accept:

```json
{"messaging_product":"whatsapp","to":"15551230001","type":"reaction","reaction":{"message_id":"wamid.palomar.EXISTING_ID","emoji":"👍🏽"}}
```

Use `emoji:""` to remove that author's reaction. The portal provides business
reaction controls; simulator message actions provide user controls. One current
reaction per author appears on its target bubble. Replacements/removals retain
immutable history and webhooks; reaction records are hidden as standalone chat bubbles.
Pending/failed business reactions do not change badges. Live history is indexed once
per conversation to avoid a history scan for every displayed message.

Payloads require an ID of 1–256 bytes and an empty emoji or one non-ASCII Unicode
grapheme of at most 128 bytes, without whitespace/control characters. Maintained
Unicode segmentation handles modifiers, flags, keycaps, and joined emoji. This is
structural validation; Palomar does not reproduce Meta's complete emoji repertoire.
Reaction targets must be retained, delivered/read messages in the same user/business
conversation, no more than 30 days old, and cannot be other reactions. Invalid
outbound targets are accepted then fail with `131009`; invalid inbound targets fail
synchronously. Targets are rechecked before delivery, including offline queue flushes. Lifecycle and
injected failures retain their normal precedence.
Use `reaction.message_id`, without a separate reply context. The request shape is
listed in [Meta's reaction example](https://www.postman.com/meta/whatsapp-business-platform/request/st3lkd6/send-reply-with-reaction-message).

Reactions share the normal auth, registration, blocking, capacity, fault, offline,
service-window, and status rules. As with other unblocked inbound actions, inbound
reactions refresh the emulator's service window; blocked actions remain local without
forwarding or refreshing it. Signed inbound payloads contain `type:"reaction"` and
`reaction:{message_id,emoji}`, with no text or fabricated reply context. Checkpoints
preserve reaction history and captured bytes without replaying actions on restore.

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

## Persistence

By default state is disposable. Enable local checkpoints with:

```sh
mkdir -p local
cargo run -- --persist local/state.json
```

The parent directory must exist. A checkpoint is written once changes pause for half a
second, at most five seconds after the first unsaved change under steady activity, and
once during graceful shutdown, on a blocking worker with no overlapping writes. Failed
saves retry even without new changes: backoff starts at half a second, doubles up to
five seconds, and resets after success. Shutdown bypasses backoff for a final save. An
idle emulator writes nothing: a manifest identical to the one last written is skipped unless
the file was removed or replaced. Media is verified on the next changed save and on
restore. An OS-managed
`state.json.lock` lease prevents concurrent Palomar processes using the same path;
the file remains after exit but its lock releases automatically, including after a
crash. The version-2 JSON manifest is bounded to 64 MiB. Media lives in the adjacent
`state.json.media/` directory, named by SHA-256 and checked against the configured
media budget. Keep the manifest and this directory together when copying checkpoints.

A crash can lose changes since the last successful checkpoint (usually under a second), including allocations
after that checkpoint; IDs issued only in that lost interval may be reused after a
process restart. Do not treat checkpoints as a durable production message ledger.
Files are staged, flushed, and renamed before the manifest commits. Obsolete media
is collected after that commit; interrupted staging files can remain after a crash.
Unix files/directories are created with modes 0600/0700. Checkpoints contain private
conversation data, phone PINs, and callback query credentials in plaintext; keep them
outside source control. Public snapshots, logs, and events continue to redact PINs
and callback queries. Graph tokens, signing secrets, and runtime settings are not
persisted; supply startup configuration again on restart.

Missing manifests start with the seed. Corrupt/unsupported manifests, inconsistent
references/counters, missing or corrupt media, and excessive storage fail startup
before serving requests. Restored accepted/sent outbound messages become failed with
local error `131000` (interrupted delivery); no recovery status webhook is fabricated.
Active webhook runs become failed and require explicit redelivery. Delivered/read
history, signed capture bytes, verified callback configuration, service windows,
templates, checkpointed resource IDs, phone state, and QR codes survive. Pending template reviews remain
pending for manual review or resubmission. No network work resumes automatically.

Version-1 checkpoints migrate before live state changes. A valid migration creates
an owner-only `state.json.v1.<sha256>.bak` copy before use. Loading preserves the
original manifest and historical signed capture bytes; the next successful save
writes version 2. Keep this backup and the media directory with the older binary
when rolling back: older binaries cannot read version-2 manifests. Conflicting or
missing owners fail validation without partially restoring state.

## Containers and distribution

```sh
docker build -t palomar:local .
docker run --rm -p 127.0.0.1:4590:4590 palomar:local
sh scripts/container-smoke.sh palomar:local
```

The multi-stage build embeds the UI and runs as UID/GID 65532 in a distroless image.
Only the container listens on all interfaces; publish on loopback for local use.
Use `/_palomar/health` for orchestrator probes; it answers on any Host. Other
routes accept loopback names or `PALOMAR_PUBLIC_URL`, so set it when other containers
call Palomar by service name (for example `PALOMAR_PUBLIC_URL=http://palomar:4590`). To persist container state, mount a
directory writable by UID 65532 and pass `--persist /your-mount/state.json`.
Container CI builds and verifies health, embedded assets, and authenticated Graph reads.
The manual **Distribution artifacts** workflow builds validated embedded binaries for
Linux, macOS, and Windows and uploads workflow artifacts; it does not publish releases.

## Implementation plan

The [design](DESIGN.md) describes the target API, not current implementation coverage.
The [multi-WABA and UI restructuring plan](docs/plans/multi-waba-ui.md) records the
ownership model, implemented phases, and remaining validation limits.
Build features in independently verifiable increments:

| Increment | Scope and acceptance | Status |
|---|---|---|
| M1a: foundation | Pinned Rust, preflight/CI configuration, config, deterministic state, auth, bounded params/logs, Graph dispatch/errors, seed reads, health/reset; HTTP contract tests | Implemented locally |
| M1b: live shell | Bounded event bus, reconnect/lag recovery, embedded portal/simulator shell, UI dev/build workflow | Implemented with SSE; WebSocket pending |
| M2a: text round trip | Text send/reply/read, monotonic delivery states, offline queue, optional service window, signed local webhook capture | Implemented locally |
| M2b: webhook reliability | Subscription verification, callback precedence, bounded HTTP retries/timeouts, redelivery, fault injection | Implemented locally |
| M3a: media | Upload/download/delete round trips with size and MIME checks; portal library | Implemented locally; codec/dimension checks pending |
| M3b: phone/WABA | Registration, verification/PIN, profiles, blocking, QR management | Implemented locally; QR images pending |
| M3c: media messages | Uploaded-ID image/document/audio/video/sticker sends, portal controls, authenticated on-demand simulator previews | Implemented locally in both directions, including sends by link |
| M4a: template management | Text-template CRUD, filters/paging, review simulation, signed status webhooks, portal editor | Implemented locally |
| M4b: template messages | Send approved text templates, validate parameters, render into conversations | Positional and named templates with text, media, or location headers, buttons, and currency/date-time parameters implemented locally ([plan](docs/plans/template-components.md)) |
| M2c: structured messages | Typed location/contact messages in both directions, signed inbound payloads, portal/simulator forms | Implemented locally |
| M2d: interactive messages | Reply-button/list sends, choice validation, signed replies, simulator controls | Implemented locally |
| M5a: simulator management | Bounded user create/rename/delete, multi-number conversations, inbound attachments | Implemented locally |
| M6d: scoped credentials | Ephemeral issue/revoke, WABA read/write permissions, media authorization, settings UI | Implemented locally; browser execution restricted |
| M6c: business owners | Bounded business CRUD, explicit WABA owners, live UI, restart/isolation contracts | Implemented locally; browser execution restricted |
| M6b: account workspace | Multi-WABA ownership, scoped subscriptions/resources, v1 migration, routed feature UI | Implemented locally; browser execution restricted |
| M6a: portal controls | Add business numbers, runtime settings, fault-rule management | Implemented locally |
| M5c: chat activity | Graph typing indicators, simulator typing bubbles, opt-in delayed read receipts | Implemented locally |
| M5b: conversation actions | Quoted text replies, inbound/outbound reactions, replacement/removal badges | Implemented locally; browser execution restricted |
| M5–M6: full UIs | CTA URL and location request messages implemented locally; product and call-permission interactive families, dynamic Flow exchange and OpenUI adoption remain | Remaining |
| M7a: Flow management | Account-owned CRUD/cloning, static JSON assets, lifecycle, checkpoints and SDK contracts | Implemented locally; structural validation subset |
| M7b: static Flows | Portal editor/preview, Flow sends, simulator forms and nfm_reply | Implemented locally; bounded static subset |
| M7c: encrypted endpoint foundation | Phone public keys, signed/encrypted endpoint diagnostics, checkpoints and independent crypto fixtures | Implemented locally; API 3.0 subset |
| M7d: endpoint forms | Frozen endpoint sends, revisioned simulator forms, encrypted INIT/BACK/data_exchange and normal completion webhooks | Implemented locally; common component subset |
| M7e: richer Flow choices | Descriptions, metadata and disabled selections across shared forms, server validation and SDK fixtures | Implemented locally; text-only rows |
| M7–M8: advanced API | Broader Flow schema/components, commerce and call signaling | Planned |
| M9a: persistence | Versioned atomic manifest, media checkpoints, exclusive process lease, conservative restart semantics | Implemented locally |
| M9b: distribution | Container build/smoke CI and manual cross-platform artifact workflow | Added; container execution requires Docker access |
| M9c: SDK compatibility | Versioned client integration matrix | Paloma 0.1.0 captured requests and live runner pass; other SDKs pending |

## Client compatibility

The [client/SDK matrix](docs/plans/sdk-compatibility.md) tracks tested subsets and
producer versions. Ordinary Rust tests replay nine requests emitted by Paloma 0.1.0;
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
claimed as tested. See the matrix for supported subsets and release-gate commands.

## Release validation

Run `sh scripts/verify-release.sh` in a normal developer terminal with Docker and
`cargo-deny` installed. It runs UI/dependency preflight, browser tests, real HTTP
transport tests, embedded and container builds, and expanded container smoke checks.
Review `ui/playwright-report/` and screenshots before creating a signed checkpoint.
See [the release validation record](docs/validation/release-gate.md) for current
results, prerequisites, and environment-dependent checks that remain outstanding.

## Rust workspace

Palomar uses two packages, with one distributable binary:

```text
Cargo.toml                    # Workspace policy and root palomar application package
crates/palomar-domain/src/     # Resource values, validation, synchronous lifecycle rules
src/                          # Server/runtime, Graph/control adapters, jobs, persistence
ui/                           # React portal and simulator
```

The server depends on `palomar-domain`; the domain has no HTTP, Tokio, filesystem,
application-state, or UI dependency. Phone transitions take explicit time and preserve
private state behind commands. Domain validation maps to the same Graph errors and
wire contracts as before. Root commands and `embed-ui` remain unchanged. Use
`cargo test -p palomar-domain` for isolated domain feedback and the existing workspace
preflight for full integration checks. See [the extraction plan](docs/plans/domain-workspace.md).

## Development

```sh
sh scripts/preflight.sh
cargo test --test contracts
PALOMAR_CHECK_UI=1 sh scripts/preflight.sh
sh scripts/build.sh
```

Preflight checks formatting, compilation, strict Clippy, and tests. The configured
CI repeats it on Linux, macOS, and Windows using the current MSRV, Rust 1.94.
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
committed. See [CONTRIBUTING.md](CONTRIBUTING.md) for implementation and review rules.

## Review remediation contracts

Media and Flow asset uploads authenticate Bearer/query credentials before reading
bodies or reserving normal upload slots. Body-only `access_token` must occur in a scalar multipart
preamble before the file, within 16 KiB and three seconds. File-before-token and
oversized/slow unauthenticated preambles return authentication errors. Prefer a
Bearer header for SDK compatibility. A supplied invalid query credential is rejected
early even if a later multipart field would otherwise override it; authenticated
header/query uploads retain normal file ordering and post-read revocation checks.

The portal keeps a default credential and explicit WABA overrides only in mounted
session memory. Navigation preserves them; reload clears them. Reset/restore clears
invalidated issued credentials without substituting an admin credential. Attachment
previews use the credential present when opened; reopen after editing it.

Repeated incompatible live events stop automatic downloads after three failures and
offer Retry. Recovery incidents can be dismissed. Only a focused simulated user's
new business messages are announced; reconnect/reset history is not announced.
Enter sends text, Shift+Enter inserts a newline, and IME composition never submits.

Checkpoint restore checks present reply/media/template owners and conversations;
deleted or evicted targets remain valid frozen history. Existing corrupt media fails
closed on save/restore. Preserve the manifest and its `.media` directory for diagnosis,
then restore a known-good pair or start with a new `--persist` path. Do not overwrite
individual blobs or discard the only backup to force a save.

Live wire fixtures and their regeneration command are documented in
[tests/fixtures/README.md](tests/fixtures/README.md).

## Webhook event console

Open **Webhooks** for the selected WABA. Callback verification and app-wide field
subscriptions are separate: verify/save a callback, select fields and versions in
**Webhook fields**, then **Save field settings**. Field settings apply to every WABA;
callback overrides and WABA activation retain their existing ownership and precedence.
The portal preserves field settings when updating a callback. Legacy callback commands
keep their previous field behavior unless `preserve_fields: true` is supplied.

Each catalog row shows its support level, version, Test action, and subscription state.
Only `v26.0` is currently implemented. Other versions are rejected rather than relabeled.
`messages` and `message_template_status_update` have live producers and synthetic tests.
`account_update` and `phone_number_quality_update` offer **Synthetic test only**
scenarios. The remaining entries are explicitly **Not implemented**: subscriptions
can be saved, but no events are produced for those fields yet.

**Test** opens a payload preview for an owned phone/account. Message scenarios include
received text and sent/delivered/read/failed status; template scenarios include
approved/rejected/paused/disabled. Sending uses the current verified effective callback,
exact-body HMAC signing, bounded retry/capacity, reset cancellation, and the journal.
A synthetic test may deliver while unsubscribed; it does not activate subscriptions,
create simulated users/messages/templates, consume faults, or open service windows.
Message tests follow override precedence; template, account, and phone-quality tests
always use the app callback, matching Meta's override rules.

Account scenarios are `account_deleted`, `account_restriction`, and
`account_violation`; none changes or deletes the selected WABA. Phone scenarios are
`onboarding` and `throughput_upgrade`, and require an owned business number. These
samples use numeric entry timestamps and keep selected phone IDs in capture
provenance, outside the signed management payload. Phone samples carry
`max_daily_conversations_per_business`; Meta removed the deprecated `current_limit` and
`old_limit` in February 2026. See
[fixture provenance and compatibility limits](tests/fixtures/README.md#management-webhook-samples).
Local provisioning, registration, or profile edits do not produce management events.

The preview assigns placeholder IDs; Send assigns the capture's ID/timestamp. The
journal preserves the actual signed bytes and labels synthetic provenance outside the
payload. Redelivery preserves that provenance and uses current callback routing.
Check the journal for success, retry exhaustion, or `queue_full`; accepting a test
capture does not guarantee delivery.

Control endpoints (local instance administration):

- `GET /_palomar/webhook-fields`: server-owned catalog and available scenarios.
- `PUT /_palomar/webhook-fields`: atomically replace app-wide fields/version settings.
- `POST /_palomar/webhook-tests/preview`: validate/preview without a callback POST.
- `POST /_palomar/webhook-tests`: capture a signed sample and schedule delivery.

Example field settings:

```json
{"fields":["messages"],"versions":{"messages":"v26.0"}}
```

Example preview/send command:

```json
{"field":"messages","version":"v26.0","scenario":"received","waba_id":"1000000000000101","phone_number_id":"1000000000000201"}
```

Existing checkpoints without field versions default to `v26.0`; version overrides
and test provenance persist in new checkpoints. Reset restores empty subscriptions.
The Rust-generated catalog fixture is validated by TypeScript and regenerated with
`sh scripts/update-protocol-fixtures.sh` alongside the event fixtures.
