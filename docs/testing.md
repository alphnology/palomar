# Testing with Palomar

Inject failures, tune timing at runtime, and check real SDKs against the emulator.
For ready-made pytest and Node loops, see the
[agent skill recipes](../skills/palomar/references/recipes.md).

## Checkpoint size and latency baseline

Run the manual diagnostic with an optimized build:

```sh
mkdir -p local/tmp/reports
PALOMAR_PERSIST_BENCHMARK_OUT=local/tmp/reports/persistence-baseline.json \
  cargo test --release --locked --test persistence_benchmark -- --ignored --nocapture
```

The diagnostic seeds fixed-clock synthetic text conversations at 0, 128, 512 and
1024 retained messages, plus a saturated 1024-message case with 4096-byte bodies.
It reports manifest bytes and five samples of changed saves, unchanged saves and
restores, summarized as minimum/median/maximum milliseconds. Restored message
counts and bodies are checked for every case. Temporary checkpoints are cleaned up.
The output path is optional; the complete JSON report also appears in stdout.

Changed saves include state capture, JSON serialization, fingerprinting, file sync
and atomic replacement. Unchanged saves still capture/serialize/hash but can skip
replacement. Restore includes schema/reference validation and committing restored
state. Measurements use warm caches and direct save calls; fixture creation, HTTP
setup, worker scheduling/debounce and media blobs are excluded. The checkpoint
worker's save cadence is described in [configuration](configuration.md#persistence).

The test is ignored during ordinary test runs and has no latency thresholds.
Compare results on the same host, build mode and workload when assessing a storage
change or adding retained history. These observations do not establish crash
recovery guarantees or cold-cache/media performance.

## Retained-media checkpoint stage profile

To separate snapshot capture and JSON encoding from media verification costs:

```sh
mkdir -p local/tmp/reports
PALOMAR_CHECKPOINT_PROFILE_OUT=local/tmp/reports/checkpoint-stages.json \
  cargo test --release --locked --lib retained_media_stage_profile -- --ignored --nocapture
```

The ignored manual profile seeds 1024 messages with 4096 ASCII or Unicode characters
and pairs zero media with 64 MiB of synthetic retained media. Five samples measure
capture, JSON encoding, manifest hashing, in-memory media hashing, existing-file
read/hash verification, production changed/unchanged saves and restore. It compares
the allocating read/hash operation with streaming verification. Each restore checks
all retained message bodies and media hashes. Temporary checkpoints are removed.

Stages run independently with warm caches; their durations are not additive and do
not isolate allocator RSS, cold storage behavior or worker scheduling. The JSON
report includes platform/build mode and raw timings, without pass/fail thresholds.
Use the sustained load diagnostic below for request latency, sampled RSS and
checkpoint age before attributing an end-to-end improvement.

Changed saves stream existing media verification through a 64 KiB scratch buffer.
They still verify every retained in-memory blob and existing media file, enforce
regular-file/size checks and atomically replace the JSON manifest. This bounds the
verification read buffer; it does not remove hashing, alter the checkpoint format,
cache file integrity results or imply that all persistence memory costs are fixed.

## Sustained persistence load

Build the release server, then run the standalone Python 3.10+ diagnostic:

```sh
cargo build --release --locked
mkdir -p local/tmp/reports
python3 -B scripts/persistence-load.py --output local/tmp/reports/persistence-load.json
```

This starts isolated loopback servers with temporary state. By default it runs two
paired repetitions of persistence enabled/disabled at 1, 8 and 32 concurrent HTTP
clients with 256-byte and 4096-byte inbound texts. Each measured interval lasts
12 seconds, after filling the 1024-message retention window. It also tests 64 MiB
of retained media at the highest concurrency and body size, then abruptly kills
one persisted server to inspect the last completed checkpoint. The full run takes
about six minutes plus setup and restore. It never connects to an external service.

For larger UTF-8 manifests at the 4096-character text limit, run a separate case:

```sh
python3 -B scripts/persistence-load.py --unicode-text --body-characters 4096 \
  --clients 32 --repeats 1 --output local/tmp/reports/persistence-load-unicode.json
```

ASCII uses one byte per character; this variant fills the text with four-byte
Unicode code points after a short sequence marker. Its `body_bytes` report field
is null because the marker length varies; `body_characters` remains exact.

The report includes throughput, sampled request latency, observed manifest
replacements/logical rewrite bytes, checkpoint age, requests ahead of the durable
checkpoint, sampled server RSS, shutdown and restart readiness. Graceful restart
must preserve the retained messages exactly. Crash restart must match the last
checkpoint; the report separately counts live retained messages missing from that
checkpoint and saved messages already evicted from the live window. Earlier evicted
messages are intentionally outside retention. Retained media downloads are verified
by SHA-256 after restart. Failures abort the diagnostic;
partial results remain in the output file. There are no performance thresholds.

The load is closed-loop with one Python thread/connection per client. Latency is
sampled every 16 requests; driver CPU/GIL, socket handling and host contention can
limit throughput. The observer polls every 100 ms and parses changed manifests,
so rewrite counts are sampled and exclude the final shutdown save. Request
watermarks become upper bounds if a worker's messages have all been evicted from
the saved window. RSS is sampled once per second and can miss transient peaks.
Restart readiness includes process startup and polling. These warm-filesystem,
inbound-only measurements do not model outbound status/retry traffic, cold storage,
physical write amplification, or power-loss durability. Compare the paired results
alongside the direct save/restore benchmark before choosing a storage format.

## Voice playback coverage

`tests/media_messages.rs` covers ownership, online state, receipt ordering, and
idempotence. `tests/persistence.rs` covers voice metadata, played receipts, signed
history, and restore without delivery replay. UI protocol tests cover snapshot and
incremental voice/played payloads. Browser tests decode the original local
`ui/browser/fixtures/voice.ogg` silence fixture and exercise native audio playback,
duplicate suppression, report errors/retry, and reset isolation. Browser requests
and SSE updates are intercepted fixtures; the Rust router suites separately prove
actual server transitions, not a combined live browser-to-Rust transport scenario.

## Local test-control clients

The [TypeScript client](../sdks/typescript/README.md) starts an isolated loopback
server or explicitly attaches to an existing test instance. It provides JSON
controls and bounded message/status/webhook expectations. Build the server first:

```sh
cargo build --locked
npm ci --prefix sdks/typescript
npm test --prefix sdks/typescript
```

The package is source-available and unpublished. Expectations observe retained
state; they do not reconstruct evicted history or provide virtual time.

The [Python client](../sdks/python/README.md) supplies the same synchronous JSON
controls and function-scoped `palomar`/`palomar_server` pytest fixtures. Select the
test binary explicitly; fixture teardown stops its owned process even if the test
fails. Install it in an isolated environment:

```sh
python3 -m venv local/tmp/venvs/test-controls
local/tmp/venvs/test-controls/bin/python -m pip install -e 'sdks/python[test]'
local/tmp/venvs/test-controls/bin/python -m pytest sdks/python \
  --palomar-binary="$PWD/target/debug/palomar"
```

## Fault injection

### Read-only diagnostic probe

`GET /_palomar/diagnostics` explains current callback/subscription configuration,
retained failed/retrying/queue-full captures and sent messages waiting for offline
simulated users. Findings include stable codes, owner IDs, counts and typed last
outcomes. They exclude callback URLs, payload bodies, tokens and PINs.

The response reports bounded observation coverage and omitted findings. Historical
capture conditions can differ from current configuration; a past successful or
failed delivery does not establish current reachability. Callback reachability is
always `unknown`: this operation performs no verification, delivery or configuration
changes. Ordinary HTTP request logging still applies. Like the other local controls,
this endpoint is instance-admin tooling, not a tenant permission boundary.

### Local traffic summaries

`GET /_palomar/traffic` summarizes bounded retained observations by WABA:
HTTP response codes, observed message statuses and callback attempt outcomes.
Optional `waba_id`, `since` and `until` parameters select an owner and an inclusive
Unix-second interval. Invalid numeric bounds or `since > until` return HTTP 400.
Requests without an attributable WABA have a separate `waba_id: null` row and are
excluded when filtering for a WABA. This is instance-admin tooling.

```sh
curl 'http://127.0.0.1:4590/_palomar/traffic?waba_id=1000000000000101&since=1700000000'
```

These are local observations, not Meta analytics, billing totals or unique message
delivery counts. Each recorded callback attempt counts once, including retries and
explicit replay attempts; rereading the summary does not accumulate counts. Status
counts come only from retained journal entries, including separately counted recovery
observations. Missing or partial journals do not imply earlier statuses.

Coverage lists retained record counts before time filtering, capacities, process
request evictions, missing/partial journals and evicted attempts in retained captures.
Message and whole-capture evictions are unknown; `complete_history` is always false.
Even a narrow interval cannot prove completeness. The instance request eviction count
is global, including with an owner filter; it does not infer which owner lost records.

Observation metadata declares process startup and the latest state boundary
(`startup`, `reset` or `restore`). Requests remain process-local across reset/restore;
message journals and callback attempts follow the replaced or restored state and may
predate process startup. Nothing reconstructs pre-startup request history. Wall-clock
filtering uses recorded seconds, including clock changes. Callback URLs, bodies,
credentials, phone numbers and raw request URLs are excluded. Ordinary request logging
still records this read after its response snapshot.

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

### Setup as code with Paloma

[`examples/paloma-iac`](../examples/paloma-iac/README.md) applies a Paloma manifest
(business profile, calling settings, conversational automation and a template) to
Palomar. Its `run.sh` checks that the manifest converges: drift on a fresh instance, a
clean `paloma apply`, no drift afterwards, and a second apply that writes nothing. CI
runs it on every change against the Paloma v0.1.1 release binary. The example's README
lists which manifest kinds work against Palomar.

## Backdated inbound messages

`POST /_palomar/sessions/{wa_id}/messages` accepts an optional `timestamp`:
Unix seconds as a nonnegative integer or decimal string, within the past 30 days,
including now. Future, older, fractional, and malformed timestamps are rejected
before mutation. Omit it for current time.

```sh
curl -H 'Content-Type: application/json' \
  http://127.0.0.1:4590/_palomar/sessions/15551230001/messages \
  -d '{"phone_number_id":"1000000000000201","timestamp":1799910000,"text":{"body":"Earlier message"}}'
```

Choose a timestamp relative to the current clock; the example is only a shape.
The message record, signed WhatsApp webhook, and phone/recipient service-window
anchor all use that timestamp. The window runs from the customer's newest message,
so an inbound older than the current anchor is recorded and delivered but leaves the
window unchanged. Other conversations are unaffected. Blocked users still do not emit webhooks or change windows. With
`enforce_window` enabled, an age of exactly 86400 seconds closes the window;
free-form sends are accepted and then fail asynchronously with code `131047`.
Reset removes windows along with conversation state. These controls let an external
consumer and Palomar agree on a closed window without advancing either process clock.

## Graph HTTP faults

Use `GET/POST/DELETE /_palomar/http-faults` to list/create/clear transient rules,
and `DELETE /_palomar/http-faults/{id}` to remove one. These controls are independent
of outbound-message faults and are intended for HTTP retry/timeout tests.

```sh
curl -H 'Content-Type: application/json' http://127.0.0.1:4590/_palomar/http-faults \
  -d '{"method":"GET","route":"phone_numbers","resource_id":"1000000000000101","waba_id":"1000000000000101","status":429,"retry_after":2,"count":2}'
```

Rules require method `GET` and an exact resource ID; no wildcard URLs or credentials
are accepted. Supported route selectors:

| `route` | `resource_id` | Required `waba_id` | Request |
|---|---|---|---|
| `debug_token` | emulator app ID | omit | `/{version}/debug_token` |
| `app` | emulator app ID | omit | `/{version}/app` |
| `permissions` | emulator app ID | omit | `/{version}/me/permissions` |
| `phone_numbers` | WABA ID | same WABA | `/{version}/{waba}/phone_numbers` |
| `message_templates` | WABA ID | same WABA | `/{version}/{waba}/message_templates` |
| `flows` | WABA ID | same WABA | `/{version}/{waba}/flows` |
| `media` | uploaded media ID | owning WABA | `/{version}/{media}` |
| `catalog` | emulator catalog ID | omit | `/{version}/{catalog}` |

The `app` and `permissions` reads check the token again after an injected delay, so a
credential revoked during the delay gets code 190 rather than a response.

`status` is optional: `429` returns Graph code `4`, `503` returns code `2`.
Only `retry_after` is supported as an injected header: integer seconds 0–3600,
allowed only with `429`, emitted as `Retry-After`. Omit it to test a headerless 429.
`delay_ms` is 0–60000; omit `status` for a delay followed by normal handling.
A positive delay or status is required. Counts are 1–1000 (default 1), with at most
64 rules and 32 concurrent injected waits; only rules with a delay take a wait.
A rule leaves the list once its count is used up, freeing its place under the cap.
Numeric fields accept a number or a base-10 string, so form-encoded rules work. Rules match in creation order; only the
first authorized matching GET consumes a use. Invalid authentication, wrong scope,
and other methods/routes/resources do not consume rules. Normal parameter validation
runs after injection, so an authorized malformed GET can consume a rule.

Reset and checkpoint restore clear rules and cancel pending delays; restart drops
rules. WABA deletion removes its rules. Credentials are checked again after delays.
Rules are isolated per emulator instance and resource, never persisted or included
in SSE snapshots. Inspect them through the HTTP controls; existing portal fault
panels manage outbound-message faults only. Media upload/download bytes, product
catalog contents, Graph writes, and arbitrary response bodies/headers are outside
this supported fault subset.

## Manual business time

Start an isolated instance with `palomar --manual-time --manual-time-start 1000`.
The optional start value is Unix seconds (otherwise the startup clock supplies it).
Business time starts at elapsed zero and moves only through these local controls:

| Control | JSON body | Effect |
|---|---|---|
| `GET /_palomar/time` | none | Mode, wall seconds, elapsed milliseconds and timer counts |
| `POST /_palomar/time/advance` | `{"to_ms":20000}` | Advance to an absolute elapsed millisecond target |
| `POST /_palomar/time/drain` | `{}` | Run queued business deadlines until idle or a budget stops the run |

Both writes accept `max_steps` (1–1024, default 256). Commands advance at most
31 days and spend at most 500 ms waiting for jobs to settle. Check `completed` and
`stop_reason`: a step budget, active external I/O, or timer capacity can leave work
unfinished. Retry the same absolute target after settlement; time cannot regress.
Concurrent advances are rejected. Timer capacity is 4096; exhaustion is reported
until reset. Drain means scheduled work is idle; an offline user's undelivered
message can still be waiting for an external action.

Message transitions, automatic reads, typing expiry, template review, callback
retry backoff and call deadlines use this clock. Due work commits at its deadline
before the next deadline runs, including callbacks it creates. Wall timestamps,
service windows and signed URL expiry use the same business time. Real network
requests, request timeouts, Graph HTTP fault delays, startup and shutdown retain
real deadlines. A blocked callback can therefore return `completed:false`.

Reset cancels queued work and clears timer failures but preserves monotonic elapsed
time. Manual mode is transient: checkpoints and `--persist` are unsupported, and a
restart creates a fresh clock. Live instances reject advance/drain; runtime clock
switching is not supported.

Owned SDK processes accept TypeScript `{ manualTime: true, timeOriginSeconds: 1000 }`
or Python `manual_time=True, time_origin_seconds=1000`. Use the clients' generic
`request` method for these controls; polling helpers do not advance time implicitly.

## Seeded callback scenarios

Manual-time instances support `GET/PUT/DELETE /_palomar/scenarios`. Configure a finite
batch before generating inputs:

```json
{"seed":42,"captures":20,"drop_bps":2500,"duplicate_bps":5000,"max_delay_ms":1000}
```

`seed` is an unsigned 32-bit integer. Probabilities are basis points (0–10000,
10000 means always); delay is selected from 0 through `max_delay_ms`
(0–60000). `captures` is 1–1000, default 100; other knobs default to zero.
Choices use SplitMix64 with three draws per eligible capture: loss, duplication,
then delay. Matching seed/configuration and serialized eligible input order produce
matching plans. Concurrent callers must control their request acceptance order.

A capture is eligible only after callback/subscription checks and acquisition of a
delivery permit. Ineligible captures do not consume the batch. Loss suppresses the
whole run immediately: the local capture becomes `dropped`, with zero attempts and
no retry. This does not reject a Graph send or alter message status. Other captures
wait their selected initial delay and produce one or two copies. Latency can reorder
arrivals across captures without reversing message transitions or rewriting their
original timestamps. Copies of one capture run sequentially; each gets the normal
bounded retry budget. Delivery succeeds if any copy succeeds. A failed extra copy
does not undo an earlier success; attempts record their zero-based `scenario_copy`.

Capture `scenario` metadata records the seed, batch sequence, delay, copy count and
loss decision. It appears in local controls, SSE and the portal inspector, outside
the immutable signed body and callback headers. Diagnostics expose configuration,
remaining budget and retained loss findings. No test metadata is sent to receivers.
The same 32 delivery permits bound queued/delayed runs; no extra worker pool is
created. A duplicate batch can make at most twice the normal request attempts.

Exhaustion restores normal delivery. Replacing or deleting configuration affects
future eligible captures; queued runs keep their selected plans. Manual redelivery
selects a new plan and preserves the original body/signature. Reset cancels pending
arrivals and clears configuration. Restart drops configuration; scenarios cannot be
used in live-time or checkpointed instances. These are local transport tests, not
claims about Meta's delivery probabilities or native timing.

[Portal scenario inspector example](../assets/screenshots/webhook-scenario-inspector.png)
shows a synthetic browser fixture with a dropped local plan and its separate signed payload.
