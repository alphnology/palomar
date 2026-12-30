# Local portfolio delivery observations

`GET /_palomar/portfolio-usage` reports unique canonical phone recipients with
actual outbound deliveries outside the customer service window in the preceding
24 hours, grouped by owning business portfolio. Multiple phones and accounts in
one portfolio share the count. Repeated recipients count once; another delivery
to that recipient extends their presence in the rolling window. The exact 24-hour
boundary is excluded. Inbound traffic, acceptance, failure, read and callback
redelivery do not add receipts.

The private ledger survives JSON checkpoints independently of message, session
and webhook retention. Reset clears it; deleting an empty business removes its
ledger. Synthetic reproduction bundles include the observations under their
existing explicit synthetic-only declaration, like message/contact content.
Snapshots and live events do not expose private receipt recipients.

This is local observation data, not a Meta quota, configured tier, billing
counter or refusal policy. Counts can be lower bounds. `complete_local_window`
becomes true after a full observed 24-hour window without recording gaps. A
checkpoint restore marks a new coverage gap, even when it contains receipts; a
checkpoint without observations starts incomplete; history is never inferred
from retained messages. Local limits are 16 tracked portfolios and 100,000
receipts, independent of Meta allowances. Recording errors mark a gap and never
fail an already delivered message. An untracked owner has a null count; any
clock regression makes the affected count unavailable until time catches up.

The implementation follows the rolling delivered-recipient definition in
[Meta's messaging limits documentation](https://developers.facebook.com/documentation/business-messaging/whatsapp/messaging-limits).
Native tier enforcement still needs verified exhaustion timing and error
fixtures. This report does not implement those missing contracts.

See [Local portfolio allowance preview](../portfolio-admission-preview.md) for related local controls.
