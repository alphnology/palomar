# Embedded Signup contract foundation

The domain crate models explicit v4/v5 and public-preview version selection,
documented retired/missing/invalid launch-version fallback to v4, business-app defaults and WhatsApp-only finish
payloads. Messaging account IDs retain existing WABA IDs. Primary WhatsApp account
IDs stay empty until the Graph API exposes them; no WAAC IDs are invented.

The ephemeral grant store accepts adapter-computed authorization-code digests,
retains at most 64 grants, expires them after five minutes and consumes each once
for its owning app. Wrong-app attempts do not consume a grant. Monotonic supplied
time prevents expired grants becoming valid again after a clock rewind. Reset and
restore adapters must clear grants; account removal can revoke them by WABA. Raw codes are not
stored or serialized. Consumed digests remain reserved until their expiry so the
same code cannot be reissued during its validity window; the adapter must generate
unpredictable codes and never deliberately recycle a code. Asset identifier bounds
are local fixture bounds; an exchange adapter must validate actual ownership and
app credentials.

## Session event fixtures

The [local preview control](../signup-events.md) exposes sourced finish, cancel and
user-reported error fixtures. It resolves finish assets from existing phone ownership
and preserves integer error codes and string milliseconds. Final-screen close emits
finish info, with no authorization-code expectation. Preview does not issue grants,
change onboarding/account state or dispatch browser events or webhooks.

## Native integration gate

This work is not an implemented browser SDK bridge or Graph OAuth endpoint.
The reviewed guides establish successful exchange as an access token plus bearer
token type, but do not establish current wrong-app, invalid, reused or expired-code
failure bodies, HTTP statuses and subcodes. Those need primary versioned fixtures
before adding a native adapter. The typed errors here are local domain errors, not
Meta error contracts. SDK message-origin validation, browser dispatch, popup
lifecycle, token issuance and debug-token scope integration remain adapter work.
The local preview inherits the existing administrative browser-origin boundary.

Sources:

- [Versions](https://developers.facebook.com/documentation/business-messaging/whatsapp/embedded-signup/versions)
- [Version 5](https://developers.facebook.com/documentation/business-messaging/whatsapp/embedded-signup/version-5)
- [Implementation and five-minute codes](https://developers.facebook.com/documentation/business-messaging/whatsapp/embedded-signup/implementation)
- [Server-side token exchange](https://developers.facebook.com/documentation/business-messaging/whatsapp/embedded-signup/onboarding-customers-as-a-tech-provider)
