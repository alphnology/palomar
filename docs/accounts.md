# Accounts, numbers and profiles

See [Local Coexistence fixtures](coexistence-fixtures.md) for related local controls.

Businesses, WABAs, business phone numbers and their lifecycle, simulated users,
business profiles, conversational automation, blocking and QR codes.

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

## Simulated users and business numbers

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

### Adding numbers through Graph

Meta's [registration guide](https://developers.facebook.com/documentation/business-messaging/whatsapp/solution-providers/registering-phone-numbers)
adds a number with `POST /{waba}/phone_numbers` and `cc`, `phone_number` and
`verified_name`, and answers only `{"id": …}`. The number starts deregistered and
`NOT_VERIFIED`, so it goes through `request_code`, `verify_code` (`123456`) and
`register` before it can send. Meta's guide requires `cc` and its
[reference](https://developers.facebook.com/documentation/business-messaging/whatsapp/reference/whatsapp-business-account/phone-number-management-api)
does not; Palomar requires it (1 to 3 digits). Meta gives no rule for combining the two,
so a `phone_number` that already starts with `cc` is used as is and any other is
prefixed with it. Names follow the control route's 1–100-character limit, which is
Palomar's own. A duplicate number, a missing or malformed field and a too-long name fail
with code 100; `migrate_phone_number=true` and `preverified_id` are refused, since
On-Premises migration and pre-verified numbers are not emulated.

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
To set the profile picture, upload a JPEG or PNG with the
[resumable upload API](media.md#resumable-uploads) and send the returned handle as
`profile_picture_handle`. An unknown handle fails with code 100 ("The profile picture
handle is invalid or expired"); requiring a JPEG or PNG is an emulator rule, since Meta
documents none. Palomar keeps no image bytes, so `profile_picture_url` becomes a stable
local URL named after the upload's SHA-256 that serves no image. `profile_picture_url`
itself is read-only.
The limits use [Meta's v23 OpenAPI profile schema](https://github.com/facebook/openapi/blob/main/business-messaging-api_v23.0.yaml).

Phone node reads retain their original default fields. Explicit `fields` additionally
expose `status`, `code_verification_status`, `quality_rating`, `name_status`,
`whatsapp_business_manager_messaging_limit` (and the deprecated `messaging_limit_tier`),
`health_status`, `webhook_configuration`, `throughput`, and `platform_type`.
`platform_type` is `NOT_APPLICABLE` until the number is registered, then `CLOUD_API`;
Meta lists that value but does not document when it applies. `account_mode` is
`LIVE` and `is_on_biz_app` is `false` (emulated numbers are Cloud API numbers, not
WhatsApp Business app ones). `last_onboarded_time` is accepted but never returned,
because it dates Embedded Signup onboarding, which Palomar does not emulate. The same
fields work on `GET /{waba}/phone_numbers`, and an unknown field fails either read.
`is_official_business_account` is `false` and `official_business_account` is
`{"oba_status":"NOT_STARTED"}`, the
[guide's](https://developers.facebook.com/documentation/business-messaging/whatsapp/official-business-accounts)
example for a number without an application: applications are not emulated, so no
number becomes official.
WABA reads with `fields` also expose `owner_business_info` as the owning business's
`{id, name}`; Meta's marketing-messages onboarding status inside it is not modeled.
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

The [phone-number request enum](https://developers.facebook.com/documentation/business-messaging/whatsapp/reference/whatsapp-business-phone-number/whatsapp-business-account-phone-number-api#waapibusinessglobalsearchstatestatus)
defines the write values as `VISIBLE` and `HIDDEN` (reviewed 2026-12-28).
`NON_VISIBLE` and `PENDING_VISIBLE` are not accepted aliases. An invalid value
rejects the entire phone update, including any PIN or display-name change in the
same request. JSON, form and query writes use the same enum. Local snapshot
visibility is not a claim that Graph exposes this write-only property on reads.
Clients that emit a different spelling need an independently recorded native
contract before Palomar can treat it as supported.

WABA reads keep `id` and `name` by default. Explicit `fields` also expose `timezone_id`
(`"1"` until changed), a stable `message_template_namespace`, `account_review_status` (`APPROVED`),
`business_verification_status` (`verified`), `whatsapp_business_manager_messaging_limit`,
and `health_status`. `GET /{waba}/subscribed_apps` returns a WABA override as
`override_callback_uri` beside `whatsapp_business_api_data`.
Local snapshots expose `phone_settings` without PIN values; `phone_changed` events
update lifecycle and profile controls. The profile editor saves only edited fields
and retains unsaved edits when unrelated live updates arrive.

### Updating a WABA

`POST /{waba}` with `name`, `timezone_id`, or both, answers `{"success": true}`, as
[Meta's reference](https://developers.facebook.com/documentation/business-messaging/whatsapp/reference/whatsapp-business-account/whatsapp-business-account-api)
documents; a request with neither fails. An empty name fails with code 100 ("name must
be a non-empty string"), and names keep Palomar's 1–100-character limit. `timezone_id`
is a string or integer ID from Meta's
[timezone table](https://developers.facebook.com/documentation/business-messaging/whatsapp/timezone-ids),
1 to 591; the update is not documented to check the table, so refusing other values is
Palomar's choice. The two other writes Meta's guides show on this node,
`is_enabled_for_insights` and `disable_marketing_messages_on_cloud_api`, are refused
with code 100 because template insights and the Marketing Messages opt-out are not
emulated.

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

## Commerce settings

`GET/POST /{version}/{phone}/whatsapp_commerce_settings` follows Meta's
[commerce settings guide](https://developers.facebook.com/documentation/business-messaging/whatsapp/catalogs/set-commerce-settings).
Each business number keeps `is_cart_enabled` (default `true`) and `is_catalog_visible`
(default `false`). A POST takes either flag as `true` or `false`, in the query string as
Meta's samples send it, or in a form or JSON body. It changes only the flags it names and
returns `{"success":true}`. A request naming neither flag changes nothing; any other
value is code 100. A GET returns
`{"data":[{"is_cart_enabled":…,"is_catalog_visible":…,"id":…}]}`, with the defaults
before any write.

Meta doesn't say what the `id` identifies; its sample value isn't the phone number ID.
Palomar returns a stable 15-digit ID derived from the phone number ID. Meta describes the
flags' effect only in the WhatsApp client, so they don't change how product or catalog
messages are sent. The settings are kept in checkpoints.

## Business compliance information

`GET/POST /{phone}/business_compliance_info` reads and replaces a number's legal entity
details, following
[Meta's reference](https://developers.facebook.com/documentation/business-messaging/whatsapp/reference/whatsapp-business-phone-number/business-compliance-information-api).
A read returns `{"data":[…]}` with one item for the number, carrying the owning
`whatsapp_business_account_id`; before any write every detail is `null` and
`is_registered` is `false`, as in Meta's example. `fields` selects among the documented
fields, and an unknown one fails with code 100.

A write needs `messaging_product: "whatsapp"`, an `entity_name` of 2 to 128 characters,
an `entity_type` (`LIMITED_LIABILITY_PARTNERSHIP`, `SOLE_PROPRIETORSHIP`, `PARTNERSHIP`,
`PUBLIC_COMPANY`, `PRIVATE_COMPANY` or `OTHER`), `grievance_officer_details` with `name`
and `email`, and `customer_care_details` with `email`; `mobile_number` and
`landline_number` are optional in both. `entity_type_custom` is required with `OTHER`
and refused with any other type, and `is_registered` is allowed only with `OTHER` and
`PARTNERSHIP`. Meta asks for valid emails under 128 characters and phone numbers in
international format without a precise rule, so Palomar requires an email with one `@`
and no spaces, and `+` followed by 3 to 15 digits. Every failure is code 100, the only
code Meta documents, and changes nothing. `entity_type` reads back in the uppercase
spelling it was written in; Meta's read example shows `Partnership` instead.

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
simulated users' composers, and the user must click send.

Create or update with `generate_qr_image: "PNG"` or `"SVG"` to include a
`qr_image_url`. Collection and individual reads also accept
`fields=code,qr_image_url.format(PNG)` (or `SVG`). The image encodes the saved
`deep_link_url`; changing its prefilled message preserves that link. Formats are
uppercase; unknown formats and conflicting format selections fail before mutation.
The core `code`, `prefilled_message` and `deep_link_url` fields are always included,
including on reads with `fields`. Without an image request the response omits
`qr_image_url`.

Images are rendered locally on demand at `/_qr/{phone}/{code}/{format}`. Use a
Bearer token as for Graph reads; scoped credentials must own the phone's WABA.
URLs use the configured public origin and contain no access credentials. Downloads
have the matching MIME type, disable caching, and stop working on deletion/reset
or credential revocation. SVG contains only numeric rectangles and no message text,
scripts or remote resources. Rendering dimensions are fixed and bounded.

Block-list and QR collection reads support `limit`, `after`, and `before`.
QR pages contain 1–25 records (default 25), ordered newest first with a stable
code tie-breaker. Block pages use ascending normalized WhatsApp IDs; their default
page size is 25, a local default because Meta does not specify one. Any positive
unsigned 64-bit block limit is accepted and bounded by retained records.
Nonempty pages include `paging.cursors`; `next` and `previous` links appear when
another page exists in that direction. Links use the configured public origin,
preserve QR `fields`/`code` filters, and exclude access credentials. Cursors are
bound to the collection and phone; malformed or foreign-phone cursors and requests
with both directions are rejected. Paging is a live view: deleted anchors remain
usable, but concurrent changes can affect subsequent pages. Empty results omit
paging. Individual QR routes keep their existing envelope and do not accept paging.

`GET /{version}/{waba}/phone_numbers` paginates owned numbers in stable ID order.
`limit` is 1–100 (default 25); `after` is the cursor from the preceding page.
Nonempty pages include `paging.cursors`; `paging.next` appears only when another
page exists, preserves `fields` and `limit`, and never includes access credentials.
Requested fields apply to each phone as on its individual node. Cursors are bound
to the WABA; malformed or foreign-WABA cursors are rejected. Backward (`before`)
paging is unsupported. Empty results return `data: []` without paging.


### In-country storage settings

`POST /{version}/{phone}/settings` accepts one feature per request: `calling`,
`user_identity_change`, or `storage_configuration`. For API v21+ the [local-storage guide](https://developers.facebook.com/documentation/business-messaging/whatsapp/local-storage)
shape is `{"storage_configuration":{"status":"IN_COUNTRY_STORAGE_ENABLED","data_localization_region":"IN"}}`.
The supported region snapshot is AU, ID, IN, JP, SG, KR, DE, CH, GB, BR, BH, ZA, AE and CA.
Disable with `{"storage_configuration":{"status":"IN_COUNTRY_STORAGE_DISABLED"}}`.
Both operations require a deregistered number; they return `{"success":true}`.
Changing storage on a registered number, unknown regions, malformed shapes, and
multiple feature objects fail with code 100 without changing settings. Meta does
not specify these failures' codes; 100 is Palomar's existing settings error.

The settings read includes `storage_configuration` when in-country storage is
configured, using the guide's uppercase status and `data_localization_region`.
Unset/disabled storage remains omitted: the guide does not define that read shape,
and the generated reference conflicts with its write/read field names. Palomar
follows the guide and does not synthesize a default status. Configuration survives
registration and checkpoints; reset clears it. It is scoped to the phone and stored
outside public snapshots/SSE. Calling settings remain independent.

This emulates configuration only; all data stays in the local emulator. No Storage
(`NO_STORAGE_ENABLED` and its retention behavior), identity-key checking, payload
encryption and the old registration-time storage parameters remain unsupported.


### Business usernames

The [Username API](https://developers.facebook.com/documentation/business-messaging/whatsapp/business-scoped-user-ids#business-usernames)
is available on business phone numbers:

- `POST /{phone}/username` with `username` and optional `transfer_action` (`none` or
  `force_transfer`) returns `{"status":"approved"}`. The number must be registered
  (`133010`). Names are normalized to lowercase; periods and underscores remain distinct.
- `GET /{phone}/username` returns `{"username":"acme_support","status":"approved"}`.
  With no current username it returns `{}`: Meta documents omission of the name,
  but no absent-name status, so Palomar omits both.
- `DELETE /{phone}/username` returns `{"success":true}` when a name was deleted and
  `{"success":false}` when none existed. The absent-name case is a local interpretation
  of the documented success boolean; Meta provides no separate error contract for it.
- `GET /{phone}/username_suggestions` returns
  `{"data":[{"username_suggestions":[]}]}` because no reserved names are allocated.

Names must have 3–35 ASCII letters/digits/periods/underscores, with at least one
letter, no leading/trailing or consecutive periods, and no `www.` prefix. The domain
and file suffix examples published by Meta are rejected: `.com`, `.org`, `.net`,
`.int`, `.edu`, `.gov`, `.mil`, `.arpa`, `.html`, `.htm`, `.txt`, `.xml`. Invalid input
is code 100. Meta's unpublished suffix/availability checks are not reproduced.

Uniqueness is case-insensitive across the emulator instance. A name held by another
number of the same portfolio needs `force_transfer` (`147005` without it); a name
held by another portfolio is unavailable (`147001`, Palomar's mapping of that case).
Transfers are atomic and keep the donor's prior change history. Both errors use the
username error envelope with `error_data.messaging_product` and `details`.

Each number may adopt two new approved names in a rolling 14-day window. A third
returns HTTP 429/code `130429`, subcode `2655131`, without `Retry-After`. Transfer
counts for the receiver; deletion does not reset the budget. Repeating the current
canonical name is a local no-op and does not consume another change. The oldest
change expires at exactly 14 days. Names and bounded change history persist
privately in checkpoints; restore validates owner references, uniqueness and history
before changing live state. Reset clears both; old checkpoints start without names.

Only the dedicated edges above are implemented. `username` on `POST /{phone}` is
explicitly rejected, including when mixed with a PIN, rather than being silently
ignored. Usernames remain outside snapshots/SSE and the UI. Reserved-name allocation,
its 10-change limit, eligibility checks, moderation/revocation, and API-triggered
`business_username_updates` webhooks are outside this subset. Business usernames do
not give simulated users usernames or change phone-number sharing.

### Disabling SIP

Palomar never enables SIP. A settings update containing only
`calling.sip: {"status":"DISABLED"}` succeeds without changing Graph calling
settings or creating a stored SIP configuration. It can accompany other supported
calling settings in the same object. Enabling SIP, supplying servers, credentials
or webhook-delivery options remains unsupported and fails before any update.
See [Meta SIP settings](https://developers.facebook.com/documentation/business-messaging/whatsapp/calling/sip).

### Field-expression parsing

Graph reads separate top-level `fields` entries without splitting commas inside
modifier arguments, quoted strings, or nested arrays/objects. Existing Flow and QR
modifiers retain their resource-specific validation. Malformed expressions return
code 100 before selection. Parsing an expression does not implement its field:
WABA analytics and call analytics remain unsupported and no metrics are invented.
See [Meta analytics field syntax](https://developers.facebook.com/documentation/business-messaging/whatsapp/analytics).

### Identity change checking

Enable or disable the [phone-number guide's identity change check](https://developers.facebook.com/documentation/business-messaging/whatsapp/business-phone-numbers/phone-numbers#identity-change-check)
with `POST /{version}/{phone}/settings` and
`{"user_identity_change":{"enable_identity_key_check":true}}` (or `false`).
This follows the explicit guide request and response; the generated Settings API
reference instead names an `enabled` field. Palomar supports the guide form and
rejects that conflicting alias. Success is `{"success":true}`. No identity object
is added to `GET /settings`, whose published response schema does not specify one.

When enabled, inbound message `contacts[]` include `identity_key_hash`, and status
webhooks include `statuses[].recipient_identity_key_hash`. Sends can provide a
top-level `recipient_identity_key_hash`. A matching value permits delivery; a stale
one is accepted synchronously and then fails with a `failed` status webhook and
code `137000`. Palomar's title/details explain the mismatch; Meta documents the
code but not that text. Sends without a hash remain unchecked and expose the
current hash through their statuses. Disabled checking omits both webhook fields.
Queued messages are checked again before delivery so a changed identity cannot
receive a message addressed to the earlier hash.

For local tests, `GET /_palomar/sessions/{wa_id}/identity` returns
`{"data":{"identity_key_hash":"..."}}`. Set an opaque fixture with
`POST` to the same control route and `{"identity_key_hash":"new-fixture"}`.
The user must already exist. Overrides affect that simulated user across business
numbers; enabling the check remains per business phone. Default hashes are stable
synthetic fixtures; overrides persist privately through checkpoints. These are
not WhatsApp/Signal key generation or a real identity-verification mechanism.
Hashes must be nonempty, contain no whitespace/control characters and fit the
emulator's 1024-byte bound. Session deletion clears its override; instance reset
clears overrides and enabled settings. Old checkpoints default to checking off.

See [Identity migration impact preview](identity-migration-preview.md) for related local controls.
