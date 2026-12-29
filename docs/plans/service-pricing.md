# Service pricing model

The domain crate contains a standard service-message allowance model based on
[Meta's pricing documentation](https://developers.facebook.com/documentation/business-messaging/whatsapp/pricing).
Callers supply the accounting month in the owning account's timezone, a confirmed
standard policy and explicit billing availability. The model counts actual
deliveries once through per-message receipts, resets on a later month, rejects
new settlements in an earlier month and bounds its count to the free allowance.

The allowance classification remains an internal foundation, separate from
Graph/webhook pricing. An independent live observation adapter now persists
monthly non-template delivery counts; it does not apply the allowance or infer
account eligibility. Exempt and free-entry-point accounting
remain explicit unsupported inputs in this model. Monetary amounts are outside
its scope.

Integration requires validated account timezone/eligibility inputs, persisted
per-phone allowances and per-message receipts, legacy checkpoint behavior,
independent current/historical fixtures and resolved status-object placement.
The existing wire behavior remains pending correction until those adapters can
use established inputs without guessing billing or account policy.

The placement ambiguity and required independent fixture matrix are recorded in
[pricing status evidence](../validation/pricing-status-contracts.md).

## Account-local delivery observations

### Settlement snapshot foundation

The domain allowance and per-message receipt support strict JSON round trips.
An allowance snapshot requires its account-local month and consumed count (0–1,000);
a receipt is explicitly pending or settled with its original month and treatment.
Missing fields, unknown fields, invalid months, out-of-range counts and treatment/date
combinations that the model cannot produce are rejected. A restored receipt retains
its classification across a month rollover without consuming another free delivery.
Legacy periods retain zero consumed free-tier messages.

These are internal model snapshots, not Graph fields or a new server checkpoint
section. An application adapter must validate phone/message ownership and restore
the allowance and receipts atomically. Missing legacy accounting must remain unknown;
it must not become a default unused allowance. The running server still persists
observations only and retains the native pricing limitations described above.

`GET /_palomar/service-usage` reports observed outbound non-template deliveries per
phone and account-local month. It records only actual delivered transitions;
acceptance, sent, failure, read and callback retries do not increment counts.
These are raw delivery observations, including any exempt/free-entry-point
traffic: they are not chargeable counts, amounts or remaining free allowances.

Timezone resolution uses the documented numeric ID table and a bundled IANA
calendar database, including daylight saving changes. Missing timezone, ID 0,
the table sentinel and unsupported IDs remain unknown. ID 474 resolves to UTC.
The clock does not depend on the host timezone or a process environment override.
The mapping's source is the
[Meta timezone table](https://developers.facebook.com/documentation/business-messaging/whatsapp/timezone-ids).

JSON checkpoints retain private constant-size current-period counters for up to
1,024 phones independently of retained messages. Restore validates owners, calendar
months and observation times before changing live state. Older checkpoints and
untracked/unknown periods return null counts and incomplete coverage; retained
messages are never used to manufacture history. Every restore starts a new
coverage interval while retaining the saved counts; a snapshot cannot establish
what happened after its capture. Reset clears observations.
Changing timezone or observing a delivery with an unknown timezone restarts
coverage. Clock regression/overflow marks a gap. `complete_local_month` requires
observation beginning in an earlier account-local month without a current gap.
It describes local deliveries only, never native account history or eligibility.
These private counters are excluded from public state/live events; synthetic
reproduction bundles include them under their existing synthetic-only declaration.

Native service pricing still requires independently verified eligibility,
exemption/FEP and billing inputs, persisted per-message settlement classification,
and resolution of pricing placement. The wire renderer remains unchanged until
these contracts are established.
