# API coverage

Every route Palomar implements, Graph and control. Each area has its own page with
the exact behavior: [messaging](messaging.md), [media](media.md),
[templates](templates.md), [Flows](flows.md), [webhooks](webhooks.md) and
[accounts](accounts.md).

See [platform scope](platform-scope.md) for whole-workflow boundaries and native
contract gates.

Local administration and SSE use `/_palomar/*`.

- `GET /health` and `GET /_palomar/health`: service health/version.
- `GET /`: redirects to the developer portal (`/portal`).
- `GET /_palomar/state`: seeded resource data and auth mode, without credentials.
- `POST /_palomar/reset`: restore seeded resources.
- `POST /_palomar/bundles/export` and `POST /_palomar/bundles/import`: bounded
  [synthetic reproduction bundles](reproduction-bundles.md) with media and atomic restore.
- `GET /_palomar/requests`: latest 256 completed requests (method, route template,
  status, correlation ID, and server-resolved WABA attribution when applicable). Raw URLs, headers, bodies, and tokens are omitted.
- `GET /_palomar/events`: live Server-Sent Events (SSE) for both UIs.
- `GET /portal` and `GET /simulator`: embedded React shells (with `embed-ui`).
- `GET /{version}/me/permissions`: the calling token's granted permissions (`whatsapp_business_management`, plus `whatsapp_business_messaging` unless it is an issued read-only credential). This is the generic Graph API permissions edge, which the WhatsApp docs do not cover; the response follows its standard `{"permission","status":"granted"}` shape.
- `GET /{version}/debug_token`: app-authenticated configured/issued token introspection; see [configuration](configuration.md#token-introspection).
- `GET /{version}/app`: the app that owns the token (`id`, `name`, `fields` selection), for any accepted token: the admin token, a WABA-scoped token, or an `{app_id}|{app_secret}` app token. Only GET resolves the alias.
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
- `POST /{version}/{waba}/phone_numbers`: add an unverified business number (`cc`,
  `phone_number`, `verified_name`); see [Accounts](accounts.md#adding-numbers-through-graph).
- `POST /{version}/{waba}`: update the account's `name` and `timezone_id` (see
  [Accounts](accounts.md#updating-a-waba)). Template insights and
  `disable_marketing_messages_on_cloud_api` are not emulated and are refused.
- `POST /{version}/{phone}/messages`: send text, media, location, contacts, reply buttons/lists, CTA URL buttons, location requests, voice call buttons, address messages, contact requests, media and product carousels, product, product list and catalog messages, reactions, or approved templates (see [Messaging](messaging.md#voice-call-buttons-address-messages-contact-requests-and-carousels)); mark inbound messages read. A Direct Send `category` other than `service` is refused (see [Messaging](messaging.md#direct-send-category)).
  Native `/{phone}/message_history` and `/{history-id}/events` are not emulated;
  [message history compatibility](message-history.md) explains the implemented
  local status journals and the remaining native contract evidence.
- `POST /{version}/{phone}/marketing_messages`: send an approved MARKETING template through the Marketing Messages API. Other types and requests containing `status` fail with #100; other template categories fail with #134100. Mark messages read through `/messages`. `product_policy` (`CLOUD_API_FALLBACK` or `STRICT`) and boolean `message_activity_sharing` are validated; every number counts as onboarded, so the policy never reroutes.
- `GET/POST /_palomar/sessions`: list/create simulated users.
- `PATCH/DELETE /_palomar/sessions/{wa_id}`: rename, change online status, or delete safely.
- `POST /_palomar/sessions/{wa_id}/messages`: send supported inbound messages/replies,
  including `{"type":"share_contact_info","context":{"message_id":…}}` to answer a
  contact request.
- `POST /_palomar/phone_numbers`: provision a local business number.
- `GET/PUT /_palomar/settings`: inspect/update nonsecret runtime preferences.
- `POST /_palomar/sessions/{wa_id}/read`: mark delivered business messages read.
- `POST /_palomar/sessions/{wa_id}/calls`: the simulated user calls a business number
  (`phone_number_id`, default the seeded number) whose calling is enabled; sends the
  `calls` `connect` webhook. One call per user and number at a time. A call nobody
  answers ends after 45 seconds (Meta allows 30 to 60). With `message_id`, the user
  taps the call button of that delivered `voice_call` message or call button template:
  the button must not have expired, and its `payload` becomes the call's `cta_payload`
  in `connect` and `terminate`.
- `POST /_palomar/sessions/{wa_id}/messages` with an interactive `call_permission_reply`
  (`response` `accept` or `reject`, and `is_permanent` when accepting): the user answers
  a call permission request (`context.message_id`), or decides from the business profile
  without a context. Palomar adds `expiration_timestamp` and `response_source`.
- `POST /_palomar/calls/{id}/answer`: the simulated user answers a ringing
  business-initiated call.
- `POST /_palomar/calls/{id}/hangup`: the simulated user hangs up a ringing or answered
  call, or declines a ringing business-initiated call. Every ending sends one `calls`
  `terminate` webhook with status `COMPLETED`; answered calls add `start_time`,
  `end_time`, and `duration`. Calls are kept in memory only (not checkpointed); the
  simulator chat header shows Call and Hang up, and Answer and Decline for an incoming
  business call; the simulator's user list tags users on a live call, and the Overview
  activity feed lists calls with how each ended. The webhook journal summarizes call
  events, call statuses and call permission replies.
- `POST /_palomar/sessions/{wa_id}/play`: play a delivered business voice message (`message_id`, optional `phone_number_id`); emits `read` if needed, then `played` once. Returns `played: false` for a repeat play.
- `GET /_palomar/conversations`: chronological message records (each includes its
  user, business number, direction, status, and optional failure).
- `GET /_palomar/webhooks`: signed captures and delivery attempt records.
- `POST /_palomar/webhooks/{id}/redeliver`: start another delivery run.
- `GET/PUT /_palomar/webhook`: inspect/configure verified app, WABA, or phone callbacks.
- `POST /_palomar/webhook/verify`: re-run the verification handshake against a saved
  callback (`scope`, `verify_token`, and `waba_id` or `phone_number_id`) without changing it.
- `GET/POST/DELETE /_palomar/http-faults` and `DELETE /_palomar/http-faults/{id}`: bounded GET failures/delays; see [testing](testing.md#graph-http-faults).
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
- `GET/POST /{version}/{phone}/whatsapp_commerce_settings`: read and set the shopping
  cart and catalog storefront flags (see [Accounts](accounts.md#commerce-settings)).
- `GET/POST /{version}/{phone}/business_compliance_info`: read and replace a number's
  legal entity details (see [Accounts](accounts.md#business-compliance-information)).
- `GET /{version}/{phone}?fields=official_business_account,is_official_business_account`:
  every number reads `{"oba_status":"NOT_STARTED"}` and `false`. Official Business
  Account applications (`/{phone}/official_business_account`) are not emulated.
- `GET/POST /_palomar/sessions/{wa_id}/identity`: inspect/replace opaque local identity fixtures (see [Identity checks](accounts.md#identity-change-checking)).
- `POST /{version}/{phone}/settings` with `user_identity_change.enable_identity_key_check`:
  enable/disable identity checking, including send hashes, inbound/status webhook hashes
  and asynchronous `137000` failures. Payload encryption and No Storage remain unsupported.
- `GET/POST /{version}/{phone}/settings`: read and update the Calling API settings
  (`calling.status`, `call_icon_visibility`, `call_hours`, `callback_permission_status`,
  `call_permission_mode`), validated as Meta documents. In-country `storage_configuration` is also supported
  on deregistered numbers (see [Accounts](accounts.md#in-country-storage-settings)); SIP signaling/configuration is rejected except a bare `sip: {"status":"DISABLED"}` no-op, and `timezone_id` is checked for shape only. `call_permission_mode` is
  kept when omitted; enabling calling without one sets `ALLOW_APPROVED_PERMISSION_ONLY`,
  Meta's default for numbers outside quality-based business-initiated calling. That
  model (eligibility, calling tiers, calls without prior permission) is not emulated,
  so `ALLOW_UNLESS_PERMISSION_REVOKED` is refused with code 100. `audio.additional_codecs`
  (`PCMA`, `PCMU`; `[]` removes them) and `voicemail` are stored and returned once set;
  see [Media](media.md#voicemail-announcements) for the announcement. Neither has an
  effect: Palomar's SDP is fixed, and calls are never answered with a voicemail
  recording. The `account_settings_update` webhook is not emitted.
- `POST /{version}/{phone}/calls`: answer user-initiated calls with `pre_accept`,
  `accept` (both need a `session` SDP answer; `accept` must repeat a pre-accepted one
  and may carry `biz_opaque_callback_data`), `reject`, and `terminate`. Signaling only:
  Palomar is not a WebRTC peer, so its SDP offer is fixed and no audio flows. Calling
  must be enabled (`138000` otherwise); wrong-state actions, unknown call IDs, and
  malformed SDP get code 100. `connect` places a call to a user (`to`, or `recipient`
  with a BSUID) with an SDP offer and optional `biz_opaque_callback_data`, and returns
  `calls[0].id`. It needs the user's call permission (`138006`), a simulated user
  (`138001`), no other call with that user (`138003`), and fewer than 100 connected
  calls to the user in 24 hours (`138012`). About a second later Palomar sends `connect`
  with the user's SDP answer and, when the user is online, the `RINGING` status; the
  simulator user answers (`ACCEPTED`) or declines (`REJECTED`, then `terminate`), and an
  unanswered call ends after 45 seconds. Only `terminate` applies to a
  business-initiated call. Four consecutive declined or missed business-initiated calls
  revoke the user's permission with an automatic `call_permission_reply` (`reject`).
  Recording and transcription are not emulated.
- `GET /{version}/{phone}/call_permissions?user_wa_id=` (or `recipient=` with a BSUID):
  the user's permission (`no_permission`, `temporary` with `expiration_time`, or
  `permanent`; Meta documents only the first two values) and the
  `send_call_permission_request` and `start_call` actions with their limits.
- Call permission requests: `POST /{version}/{phone}/messages` with an interactive
  `call_permission_request` (optional body, no header or footer). Needs calling enabled
  (`138000`); at most 1 request per 24 hours and 2 per 7 days per user (`138009`), reset
  by a connected call; refused while the user has granted permanent permission
  (`138017`). The simulator shows Allow for 7 days, Always allow, and Don't allow; the
  answer is a `call_permission_reply` message webhook whose context is the request, and
  only the newest request can be answered, for 7 days. With `callback_permission_status`
  enabled, a user's call grants a temporary permission, sent as an automatic reply whose
  context is the call. Permissions are checkpointed.
- `GET/POST/DELETE /{version}/{phone}/username`: business usernames with portfolio transfers and per-number change limits.
- `GET /{version}/{phone}/username_suggestions`: the reserved-name envelope (empty in Palomar).
- `GET/DELETE /{version}/{phone}/contact_book`: check/delete a portfolio contact by BSUID; phone interactions populate entries.
- `GET/POST/DELETE /{version}/{phone}/block_users`: manage a per-number block list with forward/backward cursor paging.
- `GET/POST/DELETE /{version}/{phone}/message_qrdls`: manage QR records with forward/backward cursor paging and PNG/SVG image URLs.
- `GET/DELETE /{version}/{phone}/message_qrdls/{code}`: read/delete a specific record.
- `GET /_qr/{phone}/{code}/{format}`: download an authenticated local PNG/SVG QR image.
- `GET/POST/DELETE /{version}/{waba}/message_templates`: list/create/delete templates,
  including Flow, call and contact information buttons, call permission request and
  limited-time offer components, catalog, single- and multi-product templates, and
  media and product card carousels. Booking appointment templates support literal notes
  and fixed or suffix-based booking links; parameterized notes remain unsupported.
  Template sends also take `tap_target_configuration`.
  Template Library browsing/creation is not emulated. Library inputs on template
  POST operations are rejected before mutation; see
  [Template Library compatibility](template-library.md).
- `POST /{version}/{waba}/message_templates/archive` and `/unarchive`: archive or
  restore up to 100 templates.
- `POST /{version}/{waba}/upsert_message_templates`: create or update a copy code
  authentication template per language.
- `GET /{version}/{waba}/message_template_previews`: Meta's preset authentication text
  for `en_US` and `es_ES`.
- `POST /{version}/{waba}/template_groups`, `GET/POST/DELETE /{version}/{group-id}`:
  template groups.
- `POST /{version}/{waba}/migrate_message_templates`: copy approved templates from a
  WABA of the same business.
- `POST /{version}/{waba}/migrate_flows`: copy Flows from a WABA of the same business.
- `GET /{version}/{flow}` with `whatsapp_business_account`, `application`, `preview` and
  `health_status` (see [Flows](flows.md#flow-details)); Flow create, publish and
  deprecate send `flows` status webhooks (see [Flows](flows.md#flow-status-webhooks)).
- `GET /_palomar/flows/{id}/preview?token=…`: what a Flow's `preview_url` opens.
- `GET/POST /{version}/{template-id}`: read/edit a template.
- `POST /{version}/{template-id}/unpause`: return a paused template to `APPROVED`.
- `GET /_palomar/templates`: current template records.
- `POST /_palomar/templates/{id}/review`: manually simulate a review decision.

`POST /_palomar/signup-events/preview` generates documented Embedded Signup session
event fixtures from existing phone ownership or explicit synthetic cancel/error
inputs. This local control issues no codes or tokens; native signup/OAuth adapters
remain unavailable. See [Signup event fixtures](signup-events.md).

Any numeric `vNN.N` version is accepted. Node reads support comma-separated `fields`;
`id` is always included. Unsupported Graph operations return an explicit error.
Responses include `x-request-id`; Graph errors use the same value as `fbtrace_id`.
Set `RUST_LOG=debug` for structured request diagnostics on stderr.

Local portfolio delivery observations and checkpoint behavior are described in
[portfolio usage](plans/portfolio-usage.md). Native tier enforcement remains gated.

Account-local non-template delivery observations are available through the local
[service usage report](plans/service-pricing.md#account-local-delivery-observations).
These counters do not change native pricing or infer billing eligibility.
