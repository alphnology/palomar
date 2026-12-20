# Portfolio messaging limit foundation

The domain ledger counts unique canonical phone recipients actually delivered to
outside a customer-service window during the rolling preceding 24 hours. Numbers
in one portfolio share a ledger. Repeated qualifying delivery extends a recipient's
presence; delivery inside a service window does not. Accepted, sent, failed, read
and played transitions do not introduce delivery observations. Receipts make
repeated delivery observations idempotent, including after validated restoration.

Allowances are explicit numeric fixtures: 250, 2,000, 10,000, 100,000 or unlimited.
No quality score, scaling eligibility or automatic promotion is fabricated. Changing
a fixture preserves usage. Local admission preview distinguishes exempt/existing
recipients from available/exhausted allowance. Observations record actual delivery
even if a local preview was exhausted. The 16-portfolio and 100,000-receipt storage
bounds are local capacity errors, independent of Meta allowance. Capacity must be
handled explicitly by an application adapter, never silently undercounted.

## Native integration gate

This foundation does not expose a Graph field or reject native send requests.
Current primary documentation establishes accounting and the public
`whatsapp_business_manager_messaging_limit` field, but reviewed sources did not
establish the exact refusal timing, HTTP status, error/subcode and payload when a
portfolio's allowance is exhausted. Spam error 131048 and classification error
131064 must not be substituted for this missing evidence. Enum names in the local
snapshot are not claimed to be native field values.

The application now records real deliveries in a private persisted ledger and
provides a local observation report; see [portfolio usage](portfolio-usage.md).
The send engine supplies resolved canonical phone recipients and the current
customer-service-window state at delivery. This adapter does not enforce native
allowances or claim complete historical usage.
Snapshot restoration validates structure and bounds; the adapter must additionally
validate its portfolio IDs against the current resource graph before installation.

Sources:

- [Messaging limits](https://developers.facebook.com/documentation/business-messaging/whatsapp/messaging-limits)
- [Error-code reference](https://developers.facebook.com/documentation/business-messaging/whatsapp/support/error-codes)
