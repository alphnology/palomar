# Messaging

Message types, interactive messages, replies and reactions, and the user IDs that
webhooks carry. The basic lifecycle (`sent`, `delivered`, `read`, offline users) is
in [Getting started](getting-started.md#text-round-trip).

## Message history

Native Graph message-history lookup and events reads are not emulated. Persisted
local status observations remain available through local state snapshots; they do
not reconstruct missing history or callback associations. See
[Message history compatibility](message-history.md) for coverage and source evidence.

## Structured messages and inbound attachments

Graph sends and `POST /_palomar/sessions/{wa_id}/messages` now accept `location`
and `contacts` alongside text and uploaded-ID media. Inbound actions use the optional
`phone_number_id` (seeded phone by default), require an online session and registered
business number, and support reply context. Business templates and callback data are
rejected for inbound messages. An object parameter sent as JSON `null` (for
example `"context": null`) counts as omitted, for clients that serialize unset fields. Unblocked inbound messages open the service window;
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

Inbound media uses an uploaded ID owned by the receiving business number. Audio may
carry `"voice": true` for a recorded voice note. A business voice message reaches Meta's
[`played` status](https://developers.facebook.com/documentation/business-messaging/whatsapp/webhooks/reference/messages/status)
after `read` when the simulated user plays it (`POST /_palomar/sessions/{wa_id}/play`);
`played` is reported once and carries no pricing. For inbound audio, the signed webhook's `audio` object always
includes `voice` (`false` when unset), following Meta's audio webhook template, which lists
it without an "only included if" note. The
simulator's paperclip stores a local file through `POST /_palomar/media` and sends it;
the same size and format checks as Graph uploads apply, and the file counts toward the
media budget. No file is fetched from an external URL.

In the simulator, preview an outbound voice attachment and start audio playback to
report `played`. Opening a preview or loading metadata does not report playback.
The user must be online and the message delivered or read. Basic audio, inbound
voice notes, and portal inspection do not report a simulated user's playback.
The receipt updates through the live event stream. If reporting fails, the message
shows an error with **Retry playback report**; pause/resume does not retry it
automatically. Repeating a successful report emits no additional played webhook.
Signed webhook attachments contain `id`, `mime_type`, and `sha256`, captions where
supported, document filenames, and `animated:false` for the supported static sticker
simulation. Bots retrieve fresh metadata and signed download URLs through Graph.
Media deletion does not change previously captured webhook bytes or frozen messages.
The portal and simulator also include location and basic contact-card composers.

## Reply buttons and lists

Send `type:"interactive"` with a button or list `interactive` object; as on Graph, `action`
may also be a JSON-encoded string. Text body is
required (1–1024 characters); optional text headers/footers allow 1–60 characters.
Following Meta's [reply buttons messages](https://developers.facebook.com/documentation/business-messaging/whatsapp/messages/interactive-reply-buttons-messages),
a button message's header may instead be one `image`, `video` or `document`, given as an
uploaded media `id` or a public `link`, as for CTA URL headers below; list headers are text only.
Button messages support 1–3 `type:"reply"` buttons with unique IDs (up to 256
characters) and titles (up to 20). List messages support at most 10 total rows across
nonempty sections; multiple sections require titles. Row IDs allow 200 characters,
titles 24, and optional descriptions 72. List button labels allow 20 characters.
Unknown or mismatched action fields, duplicate IDs, media headers on lists, and
unsupported interactive families are rejected before acceptance. These sends use the normal
free-form window, faults, offline queue, and monotonic status lifecycle.

The portal builds basic buttons/lists. The simulator draws them as WhatsApp does: reply
buttons as separate buttons under the bubble, and a list as a button that opens a
picker of its rows. Choosing one sends `button_reply` or `list_reply` through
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
simulator opens the URL in a new tab. It shows an uploaded media header, and a linked
image header once Palomar has downloaded and checked the link.
Meta documents no webhook for the tap, so none is sent.

`type:"location_request_message"` follows Meta's [location request messages](https://developers.facebook.com/documentation/business-messaging/whatsapp/messages/location-request-messages):
only a body of 1–1024 characters and `"action":{"name":"send_location"}`; headers and
footers are rejected. As on WhatsApp, the simulator shows a **Send location** button that
opens a picker: **Send your current location** sends the simulated phone's position (typed
in, since the simulator has no GPS) as a plain pin, and **Send this place** adds a name and
address. Live location isn't offered: the Cloud API doesn't deliver it. Sharing
sends an inbound `location` message whose webhook carries `context` with the business
number and the request's message ID, as in Meta's example. The control API accepts the
same answer as `{"type":"location","location":{…},"context":{"message_id":…}}`.
Both use the normal window, faults (`message_type:"interactive"`), offline queue, and
status lifecycle.

## Voice call buttons, address messages, contact requests, and carousels

These follow Meta's pages field for field. Where a page shows no header or footer,
Palomar refuses them. Every violation below is `131009` unless the text names another code.

- `type:"voice_call"`, from Meta's [call button messages](https://developers.facebook.com/documentation/business-messaging/whatsapp/calling/call-button-messages-deep-links):
  a body of 1–1024 characters and `"action":{"name":"voice_call"}` with optional
  `parameters`. `display_text` takes 1–20 characters and `payload` at most 512.
  A `ttl_minutes` outside 1–43200 is HTTP 400 code 100. The parameters are stored as
  sent; WhatsApp's defaults are `Call Now` and 10080 minutes. With calling off the send
  fails with `138000` (HTTP 401). Meta documents that rule on its Direct Send page;
  Palomar applies it to the standard send too. Tapping the button in the simulator
  calls the business: the `connect` and `terminate` webhooks carry the button's
  `payload` as `cta_payload`, as Meta's [user-initiated calls](https://developers.facebook.com/documentation/business-messaging/whatsapp/calling/user-initiated-calls)
  page describes. The button expires `ttl_minutes` after the send.
- `type:"address_message"`, from Meta's [address messages](https://developers.facebook.com/documentation/business-messaging/whatsapp/messages/address-messages):
  a body, an optional text header and footer, and
  `"action":{"name":"address_message","parameters":{"country":…}}`. `country` is
  required. Keys in `values`, `saved_addresses[].value` and `validation_errors` must be
  Meta's eleven field names, and `in_pin_code` takes at most 6 characters. Values may be
  empty; validation messages may not. Meta restricts the message to Indian businesses
  and their customers in India but documents no error for other senders, so Palomar
  doesn't enforce the restriction. The simulator shows the form's prefilled values; a
  filled-in `address_message` reply isn't emulated yet.
- `type:"request_contact_info"`, from Meta's [business-scoped user IDs guide](https://developers.facebook.com/documentation/business-messaging/whatsapp/business-scoped-user-ids):
  a body and `"action":{"name":"request_contact_info"}` only. The old name
  `contact_request` is refused. In the simulator the request shows WhatsApp's
  **Send contact info** button. It opens a sheet listing what can be sent: the phone
  number, and a username, which simulated users don't have. Closing the sheet sends
  nothing. Sending it, or
  `{"type":"share_contact_info","context":{"message_id":…}}` on the control API,
  answers a delivered request, and the chat shows the user's contact card. The webhook is a `contacts` message whose
  `contacts[0]` has `origin:"contact_request"` and
  `phones:[{"phone":"+<number>","wa_id":…,"type":"CELL"}]`, with no `vcard` and, as in
  Meta's sample, no `context`. `CELL` is the type value Meta's contacts webhook
  reference uses as its sample.
- A contact a simulated user shares directly carries `origin:"other"` and the
  contact's `vcard`, as the same guide describes. Meta names RFC 6350 but not a layout;
  Palomar writes a vCard 4.0 card from the contact's fields (`FN`, `N`, `ORG`, `TITLE`,
  `TEL`, `EMAIL`, `ADR`, `URL`, `BDAY`).
- `type:"carousel"`, from Meta's [media carousel](https://developers.facebook.com/documentation/business-messaging/whatsapp/messages/interactive-media-carousel-messages)
  and [product carousel](https://developers.facebook.com/documentation/business-messaging/whatsapp/catalogs/interactive-product-carousel-messages)
  pages:
  - Every carousel has a body of 1–1024 characters, no header or footer, and 2–10
    cards with unique `card_index` values 0–9. All cards are the same type; each page
    shows only its own.
  - Media cards (`type:"cta_url"`) need an `image` or `video` header with a public
    `link`, which is downloaded before sending like other media links. A card body is
    optional, up to 160 characters and 2 line breaks. Each card has one URL button or
    one or more `quick_reply` buttons (id 1–256, title 1–20), and every card must have
    the same kind and number of buttons.
  - Product cards (`type:"product"`) need a `product_retailer_id`, and a `catalog_id`
    that is the catalog connected to the sender's WhatsApp Business Account and the
    same on every card. Palomar keeps no product inventory, so retailer IDs aren't
    checked.
  - The simulator shows the cards in order, in a row under the bubble. Meta's pages
    document no webhook for a card's quick-reply tap. On WhatsApp the tap arrives the way
    a template quick reply does, so Palomar sends the same: a `button` message with the
    card button's `id` as `payload`, its title as `text`, and `context` naming the
    carousel. The control API takes
    `{"type":"button","context":{"message_id":…},"button":{"payload":…,"text":…}}`.

## Product, product list, and catalog messages

These follow Meta's [single-product](https://developers.facebook.com/documentation/business-messaging/whatsapp/catalogs/single-product-messages),
[multi-product](https://developers.facebook.com/documentation/business-messaging/whatsapp/catalogs/multi-product-messages)
and [catalog](https://developers.facebook.com/documentation/business-messaging/whatsapp/catalogs/catalog-messages)
message pages. Violations are `131009`.

- `type:"product"`: `action.catalog_id` and `action.product_retailer_id`, an optional
  body and footer, and no header.
- `type:"product_list"`: a text header, a body, an optional footer, and
  `action.catalog_id` with `sections` of `product_items`. At most 30 products in all;
  with more than one section, each needs a title of up to 24 characters. Meta documents a
  10-section limit only for multi-product templates, so none is applied here.
- `type:"catalog_message"`: a body of up to 1024 characters, an optional footer of up
  to 60, no header, and `"action":{"name":"catalog_message"}` with an optional
  `parameters.thumbnail_product_retailer_id`.

`catalog_id` must be the catalog connected to the sender's WhatsApp Business Account. A
catalog message needs that account to have a connected catalog. Palomar keeps no
product inventory, so product retailer IDs aren't checked, and Meta's rules for products
missing from the catalog aren't emulated. The simulator lists the products by retailer
ID. A user's cart (`order`) or product question (`referred_product`) isn't emulated yet.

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

## Direct Send category

Palomar doesn't emulate [Direct Send](https://developers.facebook.com/documentation/business-messaging/whatsapp/direct-send/send-utility-and-authentication-messages),
and treats every account as ineligible for it. A send's top-level `category` follows
Meta's documented errors:

- Omitted or `service`: an ordinary free-form send, with the usual service-window rules.
- `utility` or `authentication`: refused with code 100 and the details "Parameter
  Invalid: The 'category' value requires Direct Send, which isn't enabled for this
  account. Use an approved message template instead."
- Any other value, such as `marketing`: refused with code 100 and the message
  `(#100) Param category must be one of {AUTHENTICATION, SERVICE, UTILITY} - got "marketing".`,
  with no `error_data`, as Meta's guide shows.

Meta's guide lists the values in lower case and the error in upper case, so Palomar
matches them without regard to case; Meta doesn't document case handling. A refused
send stores no message and captures no webhook.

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
- Simulated-user usernames and parent BSUIDs (`US.ENT.…`, rejected with `131009`) are
  not emulated. [Business usernames](accounts.md#business-usernames) have dedicated
  set/read/delete edges. Authentication templates sent with `recipient` fail with `131062`.


## Contact book

Palomar follows [Meta's contact-book guide](https://developers.facebook.com/documentation/business-messaging/whatsapp/business-scoped-user-ids#contact-book) for presence checks and deletion.

`GET /{phone}/contact_book?messaging_product=whatsapp&bsuid=US.…` returns
`{"messaging_product":"whatsapp","contacts":[{"bsuid":"US.…","present":true}]}`.
`DELETE` on the same URL returns
`{"messaging_product":"whatsapp","success":true,"deleted":true}` if an entry
existed, or `deleted:false` otherwise. Unknown and foreign-portfolio BSUIDs return
successful misses. Each request takes one standard BSUID; parent BSUIDs fail with
`131009`. Missing or malformed parameters fail with `100` (these error codes are
local choices; Meta documents no error table for this edge).

Entries are shared by every WABA/phone in a business portfolio. Accepted outbound
messages/calls addressed by phone number and nonblocked inbound messages/calls add
entries. Sends/calls addressed only by BSUID do not add phone knowledge; Meta's
contact-book guide only specifies phone-number interactions. Failed validation and
blocked inbound messages do not add entries. A later phone interaction recreates a
deleted entry. Deletion does not delete the simulated user, retained messages, or
BSUID identity. The API is subject to the phone's usual Graph authorization; reads
work with read-only credentials and deletion requires write access.

The book persists privately in checkpoints, survives message eviction/session
deletion, and is cleared by reset or portfolio deletion. Older checkpoints start
with an empty book; retained history is not backfilled. Palomar bounds each portfolio
to 2,048 contacts (the combined user/message budgets); at capacity, interactions
with existing contacts work, and adding a new one requires deleting an entry.
Users whose phone numbers cannot carry a BSUID are not recorded.

Simulated users have no usernames and always share their phone numbers, so deleting
an entry does not suppress webhook phone/BSUID fields. The username privacy behavior
and 30-day phone-number cache in Meta's guide remain outside this subset. There is
no contact-book list/create API or UI; interactions populate it automatically.
