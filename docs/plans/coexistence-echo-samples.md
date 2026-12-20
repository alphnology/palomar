# Business-app echo samples

The webhook console offers synthetic `smb_message_echoes` notifications for consumer tests.
Scenarios: `text`, `text_private` and `revoke`.
Messages are returned under message_echoes. Phone-hidden samples retain BSUIDs and omit the user phone fields. Revoke references a synthetic original ID; it does not revoke a retained message.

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
[webhook reference](https://developers.facebook.com/documentation/business-messaging/whatsapp/webhooks/reference/smb_message_echoes)
and [override allowlist](https://developers.facebook.com/documentation/business-messaging/whatsapp/webhooks/override),
reviewed 2026-12-20. Hand-authored JSON value fixtures represent synthetic examples,
not captured native account traffic. Tests compare complete envelopes, verify
HMAC bytes independently, reject unowned phones and preserve business state.
