# Webhooks

The webhook tester supports `messages` scenarios `user_changed_number` and
`user_changed_user_id`, using Meta's two system-message privacy shapes. These are
explicit synthetic samples: they preserve simulator sessions, routing identities,
service windows and accepted message history. The number-hidden variant contains
no `from`, `wa_id` or contacts block. Parent BSUID enrollment is not modeled.
Actual number migration and BSUID alias resolution remain pending; these test
events do not claim that a user's identity has changed in the live emulator.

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

App subscription `POST` requires a nonempty absolute HTTP(S) `callback_url`.
An empty URL is rejected before any saved callback, fields or versions change;
it is not the local control API's callback-clearing shortcut. Use
`DELETE /{app-id}/subscriptions` for Graph subscription removal. Fields-only
Graph updates remain unsupported pending a verified WhatsApp update contract.
The separate local `PUT /_palomar/webhook-fields` operation changes fields and
versions without altering saved callback URLs or their private query strings.

The [WhatsApp endpoint guide](https://developers.facebook.com/documentation/business-messaging/whatsapp/webhooks/create-webhook-endpoint#configure-webhooks)
permits App Subscriptions setup, but the linked generic
[App reference](https://developers.facebook.com/docs/graph-api/reference/app/subscriptions/)
excludes WhatsApp configuration. Generic update examples therefore do not settle
WhatsApp fields-only merge, replacement or missing-callback behavior.

Message and call delivery select **phone override → WABA override → app callback**. As on
Meta, overrides apply only to override-capable fields (`messages` and `calls`); template
status updates and the other implemented management fields always use the app callback.
Each capture requires its own field subscription as well as WABA activation. Graph registration
keeps app fields and WABA activation separate; deleting the WABA subscription disables
forwarding for new captures. The [Meta collection](https://www.postman.com/meta/whatsapp-business-platform/request/13382743-1293399e-36eb-47a3-8b15-4a0fe8f2a9c4)
provides the WABA override reference.

On Meta the app's field subscription is set once in the App Dashboard, so many clients
only call `POST /{waba}/subscribed_apps` and set a phone `webhook_configuration`. Against
Palomar that leaves every capture `not_subscribed`, because no app fields are subscribed.
A held capture records what is missing in `missing_subscription`: `waba` is `true` when
the WABA has not subscribed the app, and `field` names the app field that is not
subscribed, for example `{"waba":false,"field":"messages"}`. The webhook console shows the
same reason. This is emulator diagnostics only; nothing about it reaches a callback.
Subscribe them once, then redeliver any held capture with
`POST /_palomar/webhooks/{id}/redeliver`:

```sh
curl -X POST -H 'Authorization: Bearer EMULATOR_TOKEN' \
  http://127.0.0.1:4590/v26.0/1000000000000001/subscriptions \
  -d object=whatsapp_business_account -d callback_url=https://app.example/webhook \
  -d verify_token=token -d fields=messages,message_template_status_update
```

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

## Webhook event console

Open **Webhooks** for the selected WABA. Callback verification and app-wide field
subscriptions are separate: verify/save a callback, select fields and versions in
**Webhook fields**, then **Save field settings**. Field settings apply to every WABA;
callback overrides and WABA activation retain their existing ownership and precedence.
The portal preserves field settings when updating a callback. Legacy callback commands
keep their previous field behavior unless `preserve_fields: true` is supplied.

Each catalog row shows its support level, version, Test action, and subscription state.
Only `v26.0` is currently implemented. Other versions are rejected rather than relabeled.
`messages`, `calls` and `message_template_status_update` have live producers and
synthetic tests. `flows` has live status changes (see
[Flows](flows.md#flow-status-webhooks)) and synthetic endpoint, client and version
alerts.
`account_update` and `phone_number_quality_update` offer **Synthetic test only**
scenarios. The remaining entries, including `smb_message_echoes` (WhatsApp Business
app echoes for coexistence numbers), are explicitly **Not implemented**: subscriptions
can be saved, but no events are produced for those fields yet.

**Test** opens a payload preview for an owned phone/account. Message scenarios include
received text, sent/delivered/read/failed status, and a `call_permission_reply` (the user
allows calls for 7 days); template scenarios include approved/rejected/paused/disabled.
Call scenarios are a user-initiated `connect` (SDP offer) and `terminate`, and a
business-initiated `business_connect` (SDP answer) and the `ringing`, `accepted` and
`rejected` call statuses. Sending uses the current verified effective callback,
exact-body HMAC signing, bounded retry/capacity, reset cancellation, and the journal.
A synthetic test may deliver while unsubscribed; it does not activate subscriptions,
create simulated users/messages/templates, consume faults, or open service windows.
Message tests follow override precedence; template, account, phone-quality and Flow
tests always use the app callback, matching Meta's override rules. Flow scenarios are
Meta's documented examples of `client_error_rate`, `endpoint_error_rate`,
`endpoint_latency`, `endpoint_availability` and `version_expiry_warning`, for a Flow of
the selected WABA; Palomar measures none of these, so they are never sent on their own.

Account scenarios are `account_deleted`, `account_restriction`, and
`account_violation`; none changes or deletes the selected WABA. Phone scenarios are
`onboarding` and `throughput_upgrade`, and require an owned business number. These
samples use numeric entry timestamps and keep selected phone IDs in capture
provenance, outside the signed management payload. Phone samples carry
`max_daily_conversations_per_business`; Meta removed the deprecated `current_limit` and
`old_limit` in February 2026. See
[fixture provenance and compatibility limits](../tests/fixtures/README.md#management-webhook-samples).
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

## Live updates

`GET /_palomar/events` streams live changes as Server-Sent Events; both UIs use it.
There is no WebSocket endpoint (`/_palomar/ws` is not implemented).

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

## Marketing preference samples

The webhook console offers synthetic `user_preferences` stop/resume samples.
Select an owned WABA and phone number. These samples use the app callback,
independent of WABA and phone callback overrides, and sign the exact captured
body. Their entry has no `time`; each preference has an integer Unix timestamp.
Only available identity fields are included. Samples survive checkpoint restore
and can be redelivered without changing their signed body.

Sending or previewing a sample does not change user preferences or enforce
marketing delivery restrictions. Interested/not-interested feedback is not a
stop/resume notification. Live preference scope and native delivery enforcement
remain gated pending verified multi-number behavior. See Meta's
[user preferences reference](https://developers.facebook.com/documentation/business-messaging/whatsapp/webhooks/reference/user_preferences)
and [callback routing reference](https://developers.facebook.com/documentation/business-messaging/whatsapp/webhooks/override).

## Business-app echo samples

The console supports synthetic `smb_message_echoes` samples. See
[business-app echo samples](plans/coexistence-echo-samples.md) for scenarios, privacy omissions and scope.

## Business-app contact samples

The console supports synthetic `smb_app_state_sync` samples. See
[business-app contact samples](plans/coexistence-contact-samples.md) for scenarios, privacy omissions and scope.

## Business-app history samples

The console supports synthetic `history` samples. See
[business-app history samples](plans/coexistence-history-samples.md) for scenarios, privacy omissions and scope.

## Account review samples

The console supports synthetic `account_review_update` samples: `approved`, `rejected`, `pending`, `deferred`.
They use the verified app callback, retain integer `entry.time`, and do not change business state.
The selected WABA supplies `entry.id`; no phone selection is required.
Payloads follow the [Meta reference](https://developers.facebook.com/documentation/business-messaging/whatsapp/webhooks/reference/account_review_update).

## Account alert samples

The console supports synthetic `account_alerts` samples: `capabilities_deferred`.
They use the verified app callback, retain integer `entry.time`, and do not change business state.
The selected WABA supplies `entry.id`; no phone selection is required.
The deferred-limit example uses the owning business portfolio ID and name. It does not measure eligibility or model other alert severity/status combinations.
Payloads follow the [Meta reference](https://developers.facebook.com/documentation/business-messaging/whatsapp/webhooks/reference/account_alerts).

## Template quality samples

The console supports synthetic `message_template_quality_update` notifications: `green_to_yellow`.
Samples use the verified app callback, including when phone or WABA callback overrides exist.
They retain integer `entry.time` and `message_template_id`, require only a WABA selection,
and reference `palomar_test_template` with a synthetic template ID; no resource is created or modified.
The sample preserves the published GREEN to YELLOW score change. It does not model native quality scoring or review transitions.
Payloads follow the [Meta reference](https://developers.facebook.com/documentation/business-messaging/whatsapp/webhooks/reference/message_template_quality_update).

## Template category samples

The console supports synthetic `template_category_update` notifications: `impending`, `changed`.
Samples use the verified app callback, including when phone or WABA callback overrides exist.
They retain integer `entry.time` and `message_template_id`, require only a WABA selection,
and reference `palomar_test_template` with a synthetic template ID; no resource is created or modified.
The impending sample keeps the current UTILITY category in `new_category`, includes `correct_category: MARKETING`, and sets an integer `category_update_timestamp` 24 hours after the sample trigger. The completed sample includes `previous_category` and the new MARKETING category, omitting the impending-only fields. Sending either sample does not schedule or perform recategorization.
Payloads follow the [Meta reference](https://developers.facebook.com/documentation/business-messaging/whatsapp/webhooks/reference/template_category_update).

## Template component samples

The console supports synthetic `message_template_components_update` samples:
`body_only` and `with_buttons`. Both retain an integer template ID and entry timestamp,
use the verified app callback despite WABA/phone overrides, and require only a WABA.
They refer to a synthetic template without creating or editing resources.

The body-only sample omits header, footer and buttons. The expanded sample includes
a text header/footer plus phone and URL buttons; each button includes only its own
phone-number or URL property. These are consumer-test fixtures rather than automatic
notifications from template edits.
Payloads follow the [Meta reference](https://developers.facebook.com/documentation/business-messaging/whatsapp/webhooks/reference/message_template_components_update).
