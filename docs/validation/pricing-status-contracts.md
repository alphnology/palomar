# Pricing status contract evidence

Reviewed 2026-12-19. This document describes an unresolved wire contract, not
observed native behavior. No native status captures were available for this review.

## Conflicting primary wording

The [status reference](https://developers.facebook.com/documentation/business-messaging/whatsapp/webhooks/reference/messages/status)
has a syntax comment that places pricing on sent and one delivered/read status.
The prose introducing its sent example describes placement on one or the other.
These descriptions cannot establish a unique omission rule. Palomar currently
includes pricing on sent and delivered, matching the syntax description.
Consequently, duplicated descriptive metadata alone does not establish duplicate
billing or a confirmed placement bug.

The same reference allows delivery to be implied by read in native sequences.
A complete contract must cover this path rather than assuming every native send
has a separate delivered callback. Arrival order and duplicate callback attempts
also cannot be used as accounting events.

## Evidence required before changing placement

Collect authorized test-account sequences for the same message ID, recording:

- Graph send version, webhook subscription version, UTC capture time, owning
  account timezone, message category and explicitly known pricing eligibility.
- Exact request and response bytes with credentials excluded; HTTP acceptance
  does not establish delivery or charging.
- Complete raw callback sequences for sent/delivered/read, delivery implied by
  read, and failure before and after sent, including retries and signatures.
- Pricing presence, omission, field values and subtype per status. Preserve the
  distinction between absent keys, null values and false values.
- Standard service messages before/after the October 2026 effective boundary,
  deliveries 1/1000/1001 in the account-local month, month rollover, known
  exemptions, free entry points and representative template categories.

Use synthetic consenting recipients. Store raw private captures outside the
repository. For shareable fixtures, remove tokens, callback queries, phone numbers,
account IDs and unrelated content consistently; label these as redacted derived
fixtures. Redaction changes signed bytes, so do not claim their original HMAC is
valid. Retain independent provenance and expected values rather than generating
expectations with the emulator renderer being tested.

## Accounting is a separate contract

Count only a confirmed delivery once, regardless of how many statuses carry
pricing metadata or how many times callbacks are retried. Persist settlement
independently of message/webhook retention. Preserve an explicit unknown-history
state when reading an older checkpoint. A zero observed count does not prove a
fresh native free allowance, account eligibility or a configured payment method.

The [pricing reference](https://developers.facebook.com/documentation/business-messaging/whatsapp/pricing)
defines the standard service allowance and account-local effective date. Its
accounting rules do not resolve the contradictory callback placement wording.
Account timezone IDs have a separate
[mapping reference](https://developers.facebook.com/documentation/business-messaging/whatsapp/timezone-ids).
Missing timezone and ID 0 must not default to UTC; UTC is ID 474.

Until primary sequences or a clarification resolve placement, preserve current
wire output and keep this native parity item open. Calendar resolution and local
observation counters can be implemented independently with explicit limitations.

## Offline sequence inspection

The primary status and pricing pages were rechecked on 2026-12-26. The placement
conflict remains: the syntax permits sent plus a delivered/read status, while the
v24.0 sent-example prose says pricing appears in sent or its associated delivered
status. There is still no independent native sequence in this repository that
settles the discrepancy. Isolated examples must not be combined into a claimed
capture of the same real message.

Use the offline inspector on a saved JSON envelope, or a JSON array of envelopes:

```sh
python3 scripts/inspect-pricing-status.py /path/to/capture.json \
  --graph-version v26.0 --webhook-version v26.0 --source native
python3 scripts/test-pricing-status.py -v
```

`--source` records caller-declared provenance (`native`, `reference` or
`synthetic`), not authentication. The report always marks the source as
unauthenticated and makes no placement conclusion. Record verified capture/HMAC
provenance separately using the requirements above. No network request, signature
verification or file modification is performed.

The inspector groups statuses by account, phone and message, assigns anonymous
message labels, preserves input order and marks repeated identical status records.
It distinguishes an absent pricing member, explicit null and an object. Reports
list recognized pricing field names and count unknown names, without printing
identifiers, contacts, callback data, timestamps or pricing values. Treat these
reports as metadata from private captures; keep source material private.

Inputs are limited to 2 MiB and 10,000 statuses. Invalid ownership/status shapes,
duplicate JSON members, non-finite numbers and captures without statuses fail
without echoing private input. Inbound messages and other webhook fields are
ignored. Mixed arrival order and duplicate records are observations only: neither
determines charging, final delivery order or capture completeness.
