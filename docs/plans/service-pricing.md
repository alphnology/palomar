# Service pricing model

The domain crate contains a standard service-message allowance model based on
[Meta's pricing documentation](https://developers.facebook.com/documentation/business-messaging/whatsapp/pricing).
Callers supply the accounting month in the owning account's timezone, a confirmed
standard policy and explicit billing availability. The model counts actual
deliveries once through per-message receipts, resets on a later month, rejects
new settlements in an earlier month and bounds its count to the free allowance.

This is an internal foundation. It is not connected to live messages, checkpoint
serialization or Graph/webhook pricing. Exempt and free-entry-point accounting
remain explicit unsupported inputs in this model. Monetary amounts are outside
its scope.

Integration requires validated account timezone/eligibility inputs, persisted
per-phone allowances and per-message receipts, legacy checkpoint behavior,
independent current/historical fixtures and resolved status-object placement.
The existing wire behavior remains pending correction until those adapters can
use established inputs without guessing billing or account policy.

The placement ambiguity and required independent fixture matrix are recorded in
[pricing status evidence](../validation/pricing-status-contracts.md).
