# Business-app history samples

The webhook console offers synthetic `history` notifications for consumer tests.
Scenarios: `thread`, `thread_private` and `declined`.
Thread samples describe phase 0, chunk 1 and progress 55 with an inbound text and its device timestamp. Hidden-phone samples omit thread id, context wa_id and message from. Declined emits documented history-consent error 2593109.

Select an owned WABA and business phone. These fields use phone callback overrides,
then WABA overrides, then the app callback. Captures omit entry-level `time`, sign
the captured JSON bytes and retain sample/phone provenance for checkpoint restore
and byte-preserving redelivery. The fixture BSUID is derived using the selected
portfolio, independently of any live client enrollment claim. Parent BSUIDs are
omitted. Synthetic usernames appear only in the phone-hidden fixtures.

These are sample payloads, not an enabled Coexistence onboarding or synchronization
adapter. Sending or previewing them does not import, send, edit or delete messages,
change contacts, open a service window, settle pricing or alter delivery counters.
Cloud API numbers remain Cloud-only. Native eligibility, duplicate/late/offboarded
request errors, sync scheduling and live mutation rules remain gated on primary
fixtures. No native Graph request or external account operation is performed.

Shapes and omissions follow the primary
[webhook reference](https://developers.facebook.com/documentation/business-messaging/whatsapp/webhooks/reference/history)
and [override allowlist](https://developers.facebook.com/documentation/business-messaging/whatsapp/webhooks/override),
reviewed 2026-12-20. Hand-authored JSON value fixtures represent synthetic examples,
not captured native account traffic. Tests compare complete envelopes, verify
HMAC bytes independently, reject unowned phones and preserve business state.
