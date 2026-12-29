# Flows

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

### Flow details

`GET /{flow}` returns Meta's default fields, and `fields` adds the rest of
[Meta's list](https://developers.facebook.com/documentation/business-messaging/whatsapp/flows/guides/flowsapi#details):

- `whatsapp_business_account` is `{id, name, timezone_id}` of the owning WABA;
  `application` is `{id, name, link}` of Palomar's single app; `link` points to
  `/portal` on the configured public origin. The owner timezone follows
  account updates and includes the account's default when unset. Meta elides both
  objects in its Flow example; this subset uses documented node fields and includes
  `timezone_id` and the application link for Pywa's typed parsers.
- `preview` is `{preview_url, expires_at}`. The link opens the Flow's first screen,
  with example data, in Palomar's portal (`/portal/flows/{id}/preview?token=…`), with no
  login: the token is the credential. A link stays the same until it expires after 30
  days or `preview.invalidate(true)` replaces it; the old
  link then stops working. Preview fields also work on collection reads. Tokens are
  kept out of snapshots and live events and persist privately with checkpoints.
  This local preview renders static screens with example data; it does not run
  endpoint exchanges or implement Meta’s interactive preview URL parameters.
- `health_status` is Meta's messaging health with the Flow first. The Flow is `BLOCKED`
  while a draft fails a publishing check Palomar enforces (a valid Flow JSON, a signed
  key for an endpoint Flow) and once it is deprecated, with code 131000, the code Meta
  shows for publishing checks; Meta documents no wording for the deprecated case.
  Palomar never throttles or blocks a published Flow, so that is `AVAILABLE`.
  `health_status.phone_number(ID)` adds the number, which must belong to the Flow's
  WABA.
- `data_channel_uri`, deprecated in favour of `endpoint_uri`, is always `null`.

### Flow status webhooks

Following [Meta's Flows webhooks guide](https://developers.facebook.com/documentation/business-messaging/whatsapp/flows/guides/flowswebhooks#statuschange),
each Flow change sends a `flows` webhook with `event: FLOW_STATUS_CHANGE`, `flow_id`,
`new_status` and, for a change, `old_status`, to the app callback (Meta has no
override for this field). Creating a Flow, cloning one, and each copy a migration
makes send "Flow NAME has been created with DRAFT status". Publishing and deprecating
send "Flow NAME changed status from DRAFT to PUBLISHED" and "… from PUBLISHED to
DEPRECATED"; Meta shows no deprecation example, so that message follows the same
wording. A Flow created already published (`publish: true`, a template's `flow_json`, a
migrated published Flow) sends the creation event and then the publish event, since
Meta does not say what it sends. A refused change and deleting a draft send nothing.
Palomar has no endpoint monitoring or version lifecycle, so it never sends `BLOCKED`
or `THROTTLED` changes, performance alerts or version warnings on its own; the
[webhook console](webhooks.md#webhook-event-console) offers those as samples.

### Migrating Flows between WABAs

`POST /{version}/{destination-waba}/migrate_flows` follows Meta's
[Flows API guide](https://developers.facebook.com/documentation/business-messaging/whatsapp/flows/guides/flowsapi#migrate).
It copies Flows from `source_waba_id` with new IDs and the same names, JSON and endpoint.
A copy is `PUBLISHED` if its source is published, otherwise `DRAFT`, so a deprecated
Flow becomes a draft. `source_flow_names` names up to 100 Flows; without it, every Flow
in the source is copied. Both fields may be sent in the query string, as in Meta's
example, or in the body, and the names may be a JSON array or its text.

The answer lists `migrated_flows` (`source_name`, `source_id`, `migrated_id`) and
`failed_flows`. A name that already exists in the destination fails with Meta's
`error_code` `"4233041"` and "Flows Migration Error: Flow with the same name exists in
destination WABA.". A name missing from the source fails with the same code and "Flows
Migration Error: Flow name not found in source WABA.", the message Meta's OpenAPI
description gives. Both accounts must belong to one business, and the access token must
cover both; otherwise the request fails with code 100 (Palomar's choice, since Meta
documents no error). More than 100 names or a list that isn't one also fails with
code 100. If the copies wouldn't fit in Palomar's 64-Flow bound, nothing is copied and
the request fails with HTTP 429.

### Flows in templates

A template's `FLOW` button opens a published Flow, and its `flow_json` creates one; see
[Flow, call and contact buttons](templates.md#flow-call-and-contact-buttons). A template
message opens and completes its Flow like a Flow message.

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
KEY`). The key can be sent as URL-encoded form data, as Meta's
[encryption guide](https://developers.facebook.com/documentation/business-messaging/whatsapp/flows/guides/whatsapp-business-encryption)
shows, or as a `multipart/form-data` text field, the body type Meta's
[API reference](https://developers.facebook.com/documentation/business-messaging/whatsapp/reference/whatsapp-business-phone-number/business-encryption-api)
documents (`curl -F business_public_key="$(cat public.pem)" …`). A multipart body may
carry only `business_public_key` and `access_token`, with no file parts. The emulator never receives the endpoint's private key. GET returns the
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

The simulator keeps each Flow form on the server. Its local control is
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

The same control drives static (navigate-only) Flow invitations, so scripts can open
one, see the screen and `flow_action_payload` data it opens with, and answer it a step
at a time instead of sending a blind `flow_completion`. Navigation runs locally and the
final submit sends the same `nfm_reply` as `flow_completion`, with `flow_token`
defaulting to `"unused"` when the send omitted it. A step that would need an endpoint
fails, since a static Flow has none. Either way of completing the invitation works
once. The conversation listing also shows each invitation's frozen opening `screen` and
`data` under `flow`.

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
invitations.

## Field-name control cases

The [Flow JSON action reference](https://developers.facebook.com/documentation/business-messaging/whatsapp/flows/guides/flowjson#data_exchange-action)
describes a custom `data_exchange` payload. Palomar preserves its resolved keys
inside the request's `data` object. A form field called `action` does not replace
the envelope's `action`, and `comment` is not treated as a reserved field name.

Shared synthetic controls exercise `action` alone, `comment` alone, a neutral name,
the original `action`/`comment` pair and a neutral `next_step`/`note` pair. The browser
runtime resolves these exact payloads; the backend test inspects the decrypted
request received by an isolated endpoint fixture and checks the complete envelope.
These are local regression controls, not captured native Meta results.

A reported native empty-payload case remains unconfirmed: changing two field names
at once cannot identify which name, definition or input caused the difference.
Before adding any field-name restriction, compare the same five isolated controls
on authorized test assets, retaining each definition, submitted values and endpoint
payload with version/provenance. No field-name rejection or silent data removal is
implemented from that observation.
