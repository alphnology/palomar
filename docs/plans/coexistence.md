# Coexistence lifecycle foundation

The domain crate models a client-owned business, WABA and number with explicit
eligibility and history-consent fixtures. It never creates a partner-specific WABA.
Each onboarding allows one contacts request and one history request, initiated
within 24 hours. Completion may happen after that initiation window. Refused
history consent accepts a history request and records documented error 2593109.

Offboarding cancels pending work. Reconnecting starts a new onboarding generation,
with fresh sync opportunities; jobs from the previous generation or another owner
cannot complete. Validated snapshot restoration cancels interrupted jobs instead
of replaying them. Restore rejects owner changes and impossible consent/error
combinations. Local typed errors do not pretend to be Meta response envelopes.

## Native integration gate

This foundation does not enable `/{phone}/smb_app_data`. The current onboarding
guide establishes request/success shapes, but its linked SMB App Data reference
was unavailable during review. Exact duplicate, late and offboarded request error
responses still require current primary fixtures before implementing the route.

Contact state-sync payloads, history chunking and message-echo renderers, verified
offboarding account events, persistence and scheduler integration remain adapter
work. Business-app-origin messages must not open or extend Cloud customer-service
windows or alter Cloud pricing. Consent refusal must remain distinct from local
capacity, recovery and test-fixture failures. Local fixture eligibility must not
claim to reproduce Meta's internal eligibility evaluation.

Sources:

- [Business app onboarding](https://developers.facebook.com/documentation/business-messaging/whatsapp/embedded-signup/onboarding-business-app-users)
- [Contact state sync](https://developers.facebook.com/documentation/business-messaging/whatsapp/webhooks/reference/smb_app_state_sync)
- [History notifications](https://developers.facebook.com/documentation/business-messaging/whatsapp/webhooks/reference/history)
- [Business app message echoes](https://developers.facebook.com/documentation/business-messaging/whatsapp/webhooks/reference/smb_message_echoes)
