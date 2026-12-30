# Templates

## Template Library

Catalogue browsing and creation from `library_template_name` are not emulated.
Library-specific inputs in template POST operations are rejected before mutation,
including when ordinary components are present. See
[Template Library compatibility](template-library.md) for the supported boundary,
verified SDK input names and outstanding native contracts.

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
"Content in This Language Already Exists". `AUTHENTICATION` templates are described
[below](#authentication-templates). Component errors still use `#131009`, since Meta
documents only some of their codes.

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
`"example":{"header_handle":["<handle>"]}` naming one [resumable upload](media.md#resumable-uploads)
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
and `status`. Cursor paging accepts a positive unsigned 64-bit `limit` (default 25) and either
`after` or `before`; page size is bounded by the retained collection, without an
undocumented 100-row ceiling. `paging.next` and `paging.previous` preserve filters
and API version, use the configured public origin,
and exclude access tokens. Supply authorization again when following links. Ordering
uses increasing IDs; paging is a live view, not a snapshot. Cursors are scoped to
the WABA and collection and remain usable after their anchor is deleted. Backward
pages select the nearest preceding records in the same increasing order. Empty
pages omit paging; requests with both `before` and `after` are rejected.
Node and collection reads accept `fields`, always retaining `id`. Meta template fields
Palomar does not model (`quality_score`, `sub_category`, and the others pinned Pywa
requests) are omitted rather than rejected; unknown names still fail. A template without
a custom TTL omits `message_send_ttl_seconds` the same way. Graph reads report an unrejected template's `rejected_reason` as `NONE`.

POST `/{template-id}` accepts `category`, `parameter_format`, `message_send_ttl_seconds`
and/or a complete replacement `components` array. Name and language are immutable. Edits
retain the ID and return to `PENDING`, except an edit of only `message_send_ttl_seconds`,
which changes no content and keeps the template's status.

### Time-to-live

Creation and edits accept `message_send_ttl_seconds` (an integer, or its decimal text in
a URL-encoded body) within the ranges of Meta's
[time-to-live guide](https://developers.facebook.com/documentation/business-messaging/whatsapp/templates/time-to-live):
utility 30 to 43200 seconds, or `-1` for 30 days; marketing 43200 to 2592000;
authentication 30 to 900, or `-1` for 30 days. A value
outside its category's range fails with code 100 and leaves no template behind; Meta
documents no error text, so the details are Palomar's. Reads return the stored value.
When an edit moves a template to a category whose range its TTL doesn't fit, the TTL is
cleared, as Meta does on an automatic category update.

A template message keeps trying to reach an offline user until its TTL passes after
acceptance: the custom TTL for utility and authentication templates, and for marketing
templates only when sent through `/marketing_messages`, as the guide's compatibility
table says; otherwise Meta's default, 10 minutes for authentication templates and 30
days for the others. After that the message is dropped: it stays `sent` and no
`delivered` webhook follows, which is how Meta reports a drop. Each accepted message
keeps the TTL its template had at acceptance.
DELETE `/{waba}/message_templates?name=hello_world` removes every language; add
`hsm_id=ID` to delete only one matching record. Storage is limited to 128 templates;
full storage returns HTTP 429. JSON and URL-encoded bodies work, with form components
encoded as a JSON array string. These are the shapes [Paloma](https://github.com/alphnology/paloma) sends.

Automatic review runs after `--template-review-delay-ms` (default 1,000 ms): names
ending `_reject` become `REJECTED`, `_pause` become `PAUSED`, and others become
`APPROVED`. `--no-auto-review-templates` leaves them pending for manual review.
The portal provides approve/reject/pause/disable actions, or use the local control:

```sh
curl -H 'Content-Type: application/json' \
  http://127.0.0.1:4590/_palomar/templates/TEMPLATE_ID/review \
  -d '{"status":"APPROVED"}'
```

Manual review may override any current status except archival, which only the Graph
calls below set; repeating a decision is a no-op.
Rejections use the simulated reason `INVALID_FORMAT`. Review changes capture signed
`message_template_status_update` webhooks containing WABA ID/time, numeric template
ID, name, language, category, event, and reason. Subscribe to that field separately
from `messages` in the webhook panel or Graph subscription API. Existing delivery
bounds, retries, redelivery, and signing apply. Creation, edits, and deletion publish
live state events; only review decisions create template-status webhooks.

### Authentication templates

Palomar builds Meta's
[copy code authentication templates](https://developers.facebook.com/documentation/business-messaging/whatsapp/templates/authentication-templates/copy-code-button-authentication-templates).
Create one through `POST /{waba}/message_templates` with `category` `AUTHENTICATION`
and these components, in either case:
- `BODY` with optional `add_security_recommendation`. The text is Meta's preset, so a
  `text` field is refused.
- An optional `FOOTER` with `code_expiration_minutes`, 1 to 90.
- `BUTTONS` with one `OTP` button: `otp_type` `COPY_CODE` and an optional `text` label
  of up to 25 characters.

`ONE_TAP` and `ZERO_TAP` buttons are documented by Meta but not emulated; they fail with
`131009`. Other invalid components fail with code 100. Like other templates, a new
authentication template is `PENDING` until reviewed. Meta says the OTP button's type
becomes `URL` after creation, so reads return
`{"type":"URL","text":"<label>"}`; Meta shows no other read-back detail, so none is
added. Edits through `POST /{template-id}` take the same components and
`message_send_ttl_seconds`. Moving a template into or out of `AUTHENTICATION` is not
implemented.

Send one as Meta shows: the code (1 to 15 characters) as the one body parameter and again
as the parameter of a `url` button at index 0. A missing parameter fails with `132000`;
a different second code, a longer code or extra parameters fail with `132012`. Sending
to a business-scoped user ID with `recipient` fails with `131062`, as Meta documents.
The simulator shows Meta's preset text, the expiration footer, the copy code button and
the beta "I didn't request a code" button. Tapping that button sends Meta's documented
button webhook with payload `DID_NOT_REQUEST_CODE`.

Meta documents the preset text for `en_US` and `es_ES` only, in its preview example.
Spanish templates (`es` and its locales) use the Spanish text; every other language uses
the English text, which is Palomar's choice. The default button label follows the
preview example, "Copy code", although the creation guide writes "Copy Code".

`POST /{waba}/upsert_message_templates` follows Meta's
[bulk management guide](https://developers.facebook.com/documentation/business-messaging/whatsapp/templates/authentication-templates/bulk-management):
`name`, `languages` (one template per language), `category` `AUTHENTICATION`, the
same components without button `text`, and optional `message_send_ttl_seconds`. A
matching name and language is updated; others are created. Meta's only example answers
`APPROVED`, so every upserted template is approved at once, with an `APPROVED` status
webhook, and the answer is `{"data":[{"id","status":"APPROVED","language"}]}` in request
order. `language`, a non-authentication category, an empty or invalid `languages` list,
or a name and language held by a template of another category fail with code 100, and
nothing is changed.

`GET /{waba}/message_template_previews?category=AUTHENTICATION` follows Meta's
[template preview guide](https://developers.facebook.com/documentation/business-messaging/whatsapp/templates/authentication-templates/template-preview).
It returns `en_US` and `es_ES` only, the languages Meta's example shows. Meta names the
filter both `language` and `languages`, and both are read. `add_security_recommendation`
adds the security sentence and `code_expiration_minutes` (1 to 90) the footer.
`button_types` must be `OTP`; Meta marks it both optional and required, so the button
labels are listed only when it is given.

### Unpausing, archiving, and unarchiving

`POST /{version}/{template-id}/unpause` follows Meta's
[template pausing guide](https://developers.facebook.com/documentation/business-messaging/whatsapp/templates/template-pausing):
a `PAUSED` template becomes `APPROVED` again. The `message_template_status_update`
webhook has `event:"APPROVED"` and the `other_info` notice from Meta's webhook reference,
`{"title":"UNPAUSE","description":"Your WhatsApp message template has been unpaused."}`.
Meta's page doesn't show a response body or an error. Palomar answers
`{"success":true}`, and code 100 when the template isn't paused.

`POST /{version}/{waba}/message_templates/archive` and `/unarchive` follow Meta's
[template archival guide](https://developers.facebook.com/documentation/business-messaging/whatsapp/templates/template-archival).
Each takes `{"hsm_ids":[…]}` with 1 to 100 template IDs (strings or integers) and
answers 200 with `archived_templates` or `unarchived_templates` and a `failed_templates`
map from ID to reason:
- Archiving accepts `APPROVED` and `REJECTED` templates. Others fail with Meta's
  "Only approved or rejected templates can be archived".
- Unarchiving restores the status the template had before, keeping a rejection's
  reason. A template that isn't archived fails with Meta's "Template is not archived".
- An ID that isn't a template of this WhatsApp Business Account fails with
  "Template does not exist in this WhatsApp Business Account". That wording is
  Palomar's, as is code 100 for an empty, missing or longer `hsm_ids` list.
- Each change sends a `message_template_status_update` webhook with `event` `ARCHIVED`
  or `UNARCHIVED`. Meta's reason is `null` for a template scheduled for deletion, so
  `ARCHIVED` carries `reason:null`; `UNARCHIVED` carries the restored reason or `NONE`.
- An archived template can't be sent. Meta names no error code for it, so the send
  fails with `132001`, which covers templates that aren't approved.

Meta deletes an archived template after 28 days and archives templates unused for
12 months; Palomar emulates neither. The portal shows Archive, Unarchive and Unpause on
each template.

### Template groups

Template groups follow Meta's
[template groups guide](https://developers.facebook.com/documentation/business-messaging/whatsapp/templates/template-groups):
- `POST /{version}/{waba}/template_groups` takes `name` (1 to 256 characters),
  an optional `description` (up to 512) and `whatsapp_business_templates`, a non-empty
  array of template IDs as integers or strings. It answers `{"id":"…"}`.
- `GET /{version}/{group-id}` answers `name`, `description`, `creation_time` and
  `update_time` (ISO 8601 with `+0000`), `whatsapp_business_account` (`id`, `name`,
  `timezone_id`, `message_template_namespace`; Meta's sample also has `currency`, which
  Palomar doesn't model), `whatsapp_business_templates` (the member templates, as a
  template read returns them, with paging cursors) and `id`. `fields` narrows it.
- `POST /{version}/{group-id}` takes any of `name`, `description`, `add_templates` and
  `remove_templates`, and answers `{"success":true}`.
- `DELETE /{version}/{group-id}` answers `{"success":true}` and keeps the templates.

As Meta says, a template belongs to at most one group and group names are unique. Meta
doesn't say whether names are unique per account or per business; Palomar checks per
WABA. Deleting a template removes it from its group. Meta documents no errors here,
so Palomar answers code 100 when a template isn't one of the WABA's own, is already in
another group, isn't a member it is asked to remove, or is both added and removed, and
when a name is taken or too long. A missing `name` is `131008`, as elsewhere. Palomar
keeps at most 64 groups. Groups are checkpointed and reset clears them. Template group
analytics are not emulated.

### Migrating templates between WABAs

`POST /{version}/{destination-waba}/migrate_message_templates` follows Meta's
[template migration guide](https://developers.facebook.com/documentation/business-messaging/whatsapp/templates/template-migration).
It recreates templates from `source_waba_id` in the destination with new IDs. The
fields may come in the query string, as in Meta's example, or in a JSON body:
- `page_number` (default 0) and `count` (1 to 500, default 500) choose a page of the
  source's templates, ordered by ID.
- `template_ids` (1 to 500) limits the copy to those templates.

Meta migrates only `APPROVED` templates with a `GREEN` or `UNKNOWN` quality score;
Palomar has no quality score, so every approved template qualifies. Copies are
`APPROVED`, like their source, and no status webhook is sent, since Meta's guide
describes none. The answer is `{"migrated_templates":[new IDs],"failed_templates":{source
ID: reason}}`. Meta lists its reasons only by example, so these are Palomar's: "Only
approved templates can be migrated", "A template with this name and language already
exists in the destination WhatsApp Business Account", and "Template does not exist in
the source WhatsApp Business Account" for a listed ID that isn't there. Both accounts
must belong to one business, and the token must cover both; otherwise the request fails
with code 100, also Palomar's choice. If the copies wouldn't fit in the 128-template
bound, nothing is copied and the request fails with HTTP 429.

### Flow, call and contact buttons

`BUTTONS` may also hold these buttons. Meta gives no per-type limit for them; they
count toward the 10 buttons.

- `FLOW`, from Meta's [Flow templates](https://developers.facebook.com/documentation/business-messaging/whatsapp/flows/guides/flows-templates)
  and [Send a Flow message](https://developers.facebook.com/documentation/business-messaging/whatsapp/flows/guides/sendingaflow)
  pages: `text` (≤ 25) and exactly one of `flow_id`, `flow_name` or `flow_json`, with
  optional `flow_action` (`navigate`, the default, or `data_exchange`) and
  `navigate_screen`. `flow_id` and `flow_name` must name a published Flow of the WABA
  without validation errors. `flow_json` must be valid, publishable Flow JSON and
  becomes a new published Flow of the WABA. Meta doesn't say how that Flow is named, so
  Palomar names it `<template name>_flow` under the `OTHER` category. The template
  stores only the Flow's ID, as Meta describes, so later reads show `flow_id`.
  `navigate_screen` must be an entry screen of the Flow. One page calls it optional,
  defaulting to the first entry screen, and the other calls it required with
  `navigate`, so Palomar treats it as optional. Palomar supports one `FLOW` button per
  template, since a message keeps one frozen Flow; Meta documents no limit.
  Invalid Flow references fail with code 100.
- `VOICE_CALL`, from Meta's [call button messages](https://developers.facebook.com/documentation/business-messaging/whatsapp/calling/call-button-messages-deep-links):
  optional `text` (≤ 20, default `Call Now`) and `ttl_minutes` of 1440 to 43200.
- `REQUEST_CONTACT_INFO`, from Meta's [business-scoped user IDs](https://developers.facebook.com/documentation/business-messaging/whatsapp/business-scoped-user-ids)
  page: no other field. Meta documents no label, so any field is refused.

### Call permission requests and limited-time offers

A `MARKETING` or `UTILITY` template may end with `{"type":"call_permission_request"}`
after a body and an optional header and footer, as Meta's [call permission request
templates](https://developers.facebook.com/documentation/business-messaging/whatsapp/templates/utility-templates/utility-call-permission-request-templates)
show. Meta says it "cannot be combined with other interactive components", so
buttons and offers are refused.

A [limited-time offer](https://developers.facebook.com/documentation/business-messaging/whatsapp/templates/marketing-templates/limited-time-offer-templates)
template is `MARKETING` and has a
`{"type":"limited_time_offer","limited_time_offer":{"text":…,"has_expiration":…}}`
component with `text` ≤ 16. Its body holds at most 600 characters, its copy code
example at most 15, and it has no footer and only an `IMAGE` or `VIDEO` header.
Meta's creation table marks the copy code and URL buttons as required, but its send
table treats the copy code as optional, so Palomar requires neither.

Meta's lowercase spellings of these component types are kept on reads.

### Catalog, product and carousel templates

These are `MARKETING` templates; Meta allows them in no other category. Palomar
creates them without checking the catalog, since Meta documents no creation error for
a missing one; sending needs the catalog linked to the account (see below).

- A [catalog template](https://developers.facebook.com/documentation/business-messaging/whatsapp/catalogs/catalog-template-messages)
  has a `BODY` (≤ 1024), an optional `FOOTER` and one `CATALOG` button (label ≤ 25).
- A [single-product template](https://developers.facebook.com/documentation/business-messaging/whatsapp/catalogs/spm-template-messages)
  has a `PRODUCT` header with no example, a `BODY` of at most 160 characters, an
  optional `FOOTER` and one `SPM` button. Meta writes the types in lowercase
  (`"format":"product"`, `"type":"spm"`); reads return them in uppercase like the
  other types.
- A [multi-product template](https://developers.facebook.com/documentation/business-messaging/whatsapp/catalogs/mpm-template-messages)
  has a `TEXT` header (≤ 60, one variable), a `BODY`, an optional `FOOTER` and one
  `MPM` button.
- A [media card carousel template](https://developers.facebook.com/documentation/business-messaging/whatsapp/templates/marketing-templates/media-card-carousel-templates)
  has a `BODY` and a `CAROUSEL` component of 2 to 10 cards. Each card has an `IMAGE`
  or `VIDEO` header with an upload handle, an optional body of at most 160 characters,
  and up to two `QUICK_REPLY`, `URL` or `PHONE_NUMBER` buttons. Every card has the
  same components.
- A [product card carousel template](https://developers.facebook.com/documentation/business-messaging/whatsapp/catalogs/product-card-carousel-template-messages)
  has a `BODY` and a `CAROUSEL` of exactly two cards, each with a `PRODUCT` header and
  one `SPM` or `URL` button, and no card body.

Meta's pages show each family with only these components, so Palomar refuses other
combinations: a carousel template has only its body and carousel, and a `CATALOG`,
`MPM` or `SPM` button is the template's only button. Violations fail with `131009`.

Review jobs share the 256-slot pending-work budget with message lifecycles. Rapid
edits/deletions may leave stale jobs until their deadlines; stale revisions and
removed records cannot change state or emit decisions. Reset/shutdown cancels review
jobs, and template IDs are not reused. Reset clears templates and review captures.

The portal edits text components and previews the first example row as escaped text;
unchanged body examples retain additional rows. Unsaved drafts survive status updates.
Management and sending support text components and buttons with positional or named
variables, media or location headers, Flow, call and contact information buttons, call
permission requests, limited-time offers, tap target overrides, catalog, single- and
multi-product templates, media and product card carousels, and copy code
authentication templates. The portal creates catalog and product templates; carousel
templates are created through the API, and editing one in the portal keeps its cards.
**One-tap and zero-tap authentication templates, category reassignment,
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
described in [Sending media by link](media.md#sending-media-by-link). An optional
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

A `flow` button component takes an optional
`{"type":"action","action":{"flow_token":…,"flow_action_data":{…}}}`; `flow_token`
defaults to `unused`. The Flow opens as a Flow message would: Palomar freezes it into
the message as `template.flow`, and the simulator user completes it the same way,
with the same `nfm_reply` webhook. The Flow must still be published when the template
is sent. A migrated template keeps opening the source WABA's Flow.

A `voice_call` button component may omit `index`, as Meta's example does, and takes an
optional `{"type":"ttl_minutes","ttl_minutes":…}` (1 to 43200) and
`{"type":"payload","payload":…}` (at most 512 characters). Without a send value the
template's `ttl_minutes` applies, else Meta's 10080. With calling off, the send fails
with `138000`. Tapping the button in the simulator calls the business until the
button expires, and the call's `connect` and `terminate` webhooks carry the payload
as `cta_payload`. A `REQUEST_CONTACT_INFO` button takes no component; a tap shares
the user's number with the same `contacts` webhook as the interactive request.

A call permission request template follows the same rules as the interactive
request: calling must be enabled, and both kinds count toward the same request
limits. The user's answer is a `call_permission_reply` whose context is the template
message.

A limited-time offer send needs
`{"type":"limited_time_offer","parameters":[{"type":"limited_time_offer","limited_time_offer":{"expiration_time_ms":…}}]}`
with a positive UNIX time in milliseconds (`132000` when missing, `132012` when
invalid), and the offer's coupon code holds at most 15 characters. The message keeps
`template.limited_time_offer`; the simulator shows the expiration and hides the copy
code once the offer has expired, as Meta describes.

A [tap target override](https://developers.facebook.com/documentation/business-messaging/whatsapp/templates/tap-target-url-title-override)
is a send component
`{"type":"tap_target_configuration","parameters":[{"type":"tap_target_configuration","tap_target_configuration":[{"url":…,"title":…}]}]}`.
Each entry needs an `http` or `https` `url` (≤ 2048, an emulator bound) and a
`title`. Meta lists text, image and header-less templates, so other headers fail with
`132012`. Meta requires a fully verified, high-quality account; every emulated account
qualifies, so ineligibility isn't emulated. The simulator shows each title as a link.

Catalog, product and product card sends need the catalog connected to the sender's
WhatsApp Business Account, as the free-form catalog and product messages do: with
none linked, or a `catalog_id` naming another catalog, the send fails with `131009`.
Palomar keeps no inventory, so product retailer IDs are not checked.

- A `CATALOG` button takes an optional
  `{"type":"action","action":{"thumbnail_product_retailer_id":…}}`; without it,
  WhatsApp shows the catalog's first product.
- A single-product send needs the header parameter
  `{"type":"product","product":{"product_retailer_id":…,"catalog_id":…}}` (`132000`
  when missing).
- An `mpm` button needs
  `{"type":"action","action":{"thumbnail_product_retailer_id":…,"sections":[…]}}`
  with 1 to 10 sections holding at most 30 products, and section titles of at most 24
  characters. Meta's page doesn't say which fields are required; Palomar requires both,
  as every example has them, and requires a title on each section when there is more
  than one, as a free-form product list does.
- A `carousel` component lists `cards`, each with its `card_index` (numbered from 0,
  each once) and the card's `header`, `body` and `button` components. A media card
  carousel sends exactly the cards its template defines, each header an `image` or
  `video` by `id` or `link`. A product card carousel sends 2 to 10 cards, each with a
  product header. Meta gives no minimum, so Palomar uses the free-form product
  carousel's 2. A wrong card count fails with `132000`; other card errors with
  `132012`. Card bodies render within 160 characters (`132005`).

The simulator shows catalog buttons, the products of an `mpm` button, product headers
and the cards; a card's quick reply sends the same `button` reply as a template
button. Catalog and product taps open nothing, and Meta's `order` webhook isn't
emulated yet.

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
`132015` paused, `132016` disabled (an archived template fails with `132001`), `132000` parameter-count mismatch, `132012` parameter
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

## Optimized delivery scope

Template POST operations reject `optimization_spec` with Graph code 100 before
creation, edits, or lifecycle actions. Palomar cannot schedule optimized template
delivery or construct Meta-managed audiences. It must not acknowledge a schedule
by silently storing an ordinary template. Explicit Marketing Messages API sends
remain supported; this guard does not emulate optimized audiences or auctions.

Contract: [Meta optimized templates](https://developers.facebook.com/documentation/business-messaging/whatsapp/marketing-messages/optimization-features/create-optimized-templates).

## Booking appointment templates

Palomar supports the documented subset of Meta's [booking appointment templates](https://developers.facebook.com/documentation/business-messaging/whatsapp/templates/utility-templates/booking-appointment-templates):
`UTILITY`, one `TEXT` header, one body, an optional footer, and a `BUTTONS` component
containing only `{"type":"booking_status"}`. Its fixed label is **View details**.
The button may define `booking_url` and `booking_management_url`, each with a `url`
and, for a URL ending in `{{1}}`, a one-value `example` array. URLs use HTTP(S),
contain at most 2000 characters, and accept only that final positional suffix.
Optional `notes: {"text":"Please arrive early."}` holds literal text up to 1024
characters and three web links. Named body/header parameters retain their ordinary
validation. Parameterized notes and note examples are rejected: Meta's current guide
uses `param_name` in its send syntax and `parameter_name` in its example, so that
part remains unresolved.

Send an approved booking template with a button component like:

```json
{
  "type": "button",
  "sub_type": "booking_status",
  "index": 0,
  "parameters": [{
    "type": "action",
    "action": {
      "booking_status": {
        "start_datetime": "2026-03-15T09:00:00-07:00",
        "location": "123 Main St",
        "booking_url": "ABC"
      }
    }
  }]
}
```

`start_datetime` is required; `end_datetime` is optional. Palomar accepts real
calendar dates in the guide's extended ISO 8601 form, with seconds, optional
fractional seconds, and `Z` or a signed `HH:MM` zone. Supply at least one of
`location` (up to 100 characters), `booking_url`, or `phone_number`. Optional
`email` accepts up to 254 characters. Send `booking_url` and
`booking_management_url` only as suffix strings for parameterized URLs defined on
the template; fixed URLs are retained automatically. Bare static header/body send
components are accepted. Booking actions cannot contain Flow or catalog arguments.
Meta documents no booking-specific errors; failures use Palomar's existing template
validation errors.

Each accepted message freezes its resolved links, dates, contact fields and notes.
They survive edits/deletion of the template and checkpoint restoration. Once the
message reaches the simulated user, **View details** opens a keyboard-accessible
dialog showing those frozen values. Text is escaped and only HTTP(S) links are
clickable. Viewing details emits no reply/webhook. The portal send form currently
directs booking sends to the Graph API so callers can supply the appointment fields.

[Simulator booking details preview](../assets/screenshots/booking-details-mobile.png).

## Sending an appointment from the portal

Approved appointment templates expose structured start/end time, location, phone,
email and URL suffix fields in the template sender. Times use the browser's local
time zone and are converted to UTC for the booking status action. The sender
requires a start time, a supported contact method and any required URL suffixes.
Choose a business number belonging to the template's account.

Booking details display static bold, italic, strikethrough, code, bullets and web
links as safe text markup. Arbitrary HTML and non-web link schemes are not executed.
Booking and management links are validated as absolute HTTP(S) URLs, including
their hosts and ports. Invalid hosts or malformed/out-of-range ports fail before
template creation. Validation preserves the original template URL text and its
supported final `{{1}}` suffix; it does not canonicalize stored appointment links.

Parameterized notes remain unsupported pending a consistent native contract; this
form does not introduce new booking APIs.

See [Retained local template usage](template-usage.md) for related local controls.
