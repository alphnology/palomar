# Platform scope and parity

Palomar targets WhatsApp Cloud API compatibility for local integration tests. The
[route inventory](api-coverage.md) and linked behavior pages describe implemented
contracts. A source page appearing in Meta's documentation is not a claim that
Palomar implements that workflow. Unsupported operations must not acknowledge
success without performing their documented effects.

This table describes current behavior, not permanent exclusions from the parity
target. New subsets need verified wire contracts and observable local behavior.

| Family | Current local boundary | Evidence needed for expansion |
| --- | --- | --- |
| Messaging, media, templates, Flows and webhooks | Implemented subsets are listed in the route inventory, including local simulation controls. | Exact native requests, responses, events and failure cases for each remaining operation. |
| Businesses, accounts, numbers and credentials | One app, immutable ownership, local seeded/provisioned resources and scoped test credentials. | Ownership/access transitions and failure contracts before transfer or partner workflows. |
| Business users and system-user assignments | No Business Manager user directory; local issued credentials are tokens, not users. | Controlled user fixtures, listing defaults, tasks, permissions and cross-business errors. |
| Calling | Call signaling/status and permission simulation; no working audio bridge or SIP service. | Real local transport tests and native signaling fixtures before claiming media interoperability. |
| Analytics, pricing and reach estimates | Local traffic/journal observations are available; they are not Meta billing or auction predictions. | Independent native fixtures for attribution, time zones, empty buckets, pricing settlement and estimation policies. |
| Embedded Signup and Coexistence | Local event previews and domain models are distinct from a complete hosted OAuth/signup or device-sync workflow. | Native failure/event fixtures, browser trust boundaries and lifecycle integration. |
| Regional payments and billing migration | No payment processor, funds movement or complete payment/order lifecycle. | Separate wire-only rehearsal design and native fixtures; real provider integration needs its own scope. |
| Multiple responders and thread control | Callback precedence does not implement conversation handover between responders. | Responder ownership, routing transitions, handover events and conflicts. |
| Evolving account models | Existing documented legacy phone-ID behavior remains usable; shared-number/new account-model migration is not implemented. | Applicable rollout/version contracts and explicit migration behavior, rather than assumptions about future mandatory phases. |
| Provider administration | No complete partner-solution, credit-sharing, client-business or preverified-number service. | Individually sourced workflows, local resource models and ownership/permission boundaries. |
| External provider adapters | Native Meta routes do not impersonate ACS, Twilio or other providers. | A separately documented adapter with that provider's own authentication and event contracts. |
| Storage and developer tools | Local JSON checkpointing and published SDK/test tooling are documented separately. | A concrete portability or deployment requirement before adding storage backends or process-wide HTTP interception. |

Local controls under `/_palomar/` are emulator APIs. They do not establish the shape
of a similarly named native Graph edge. Domain foundations likewise do not imply
that an HTTP endpoint, persisted workflow or UI is available.

## Source conflicts

When primary guides, references and versioned schemas disagree, retain the known
supported behavior or reject the unsupported operation explicitly. Do not resolve
unknown fields or errors by returning empty lists, plausible zero analytics,
synthetic roles, or fabricated provider success. Verify a native fixture or a
consistent primary contract before expanding the public surface.

Relevant primary references include Meta's [Business system users](https://developers.facebook.com/docs/graph-api/reference/business/system_users/),
[conversation routing](https://developers.facebook.com/documentation/business-messaging/whatsapp/conversation-routing/overview),
and [account model evolution](https://developers.facebook.com/documentation/business-messaging/whatsapp/account-model-evolution).
These establish platform families; the linked Palomar behavior pages remain the
source of truth for current emulator support.
