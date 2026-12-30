# Identity migration impact preview

`POST /_palomar/identity-migration/preview` inventories retained state that a future
recipient identity migration would need to handle. This read-only local control
neither migrates a user nor creates an alias or system webhook. Native queued-send,
reply, alias and service-window migration semantics remain unresolved.

```sh
curl -s http://localhost:4590/_palomar/identity-migration/preview \
  -H 'Content-Type: application/json' \
  -d '{"phone_number_id":"1000000000000201","previous_wa_id":"15551230001","new_wa_id":"15551230999"}'
```

The old number must identify an existing simulated user. Numbers must be distinct,
valid phone identities (optional leading `+` is normalized); the target must support
a simulated BSUID. Parent BSUIDs, unknown phones and extra parameters are refused.
The phone determines the business portfolio. Counts cover phones in every WABA
owned by that portfolio, excluding other portfolios.

The response identifies `scope: local_identity_migration_preview`, `applied: false`,
`native_migration_supported: false`, the business, proposed source/target identifiers,
and counts of retained messages, pending outbound messages, reply links, service
windows, block-list membership and known contact-book entries. Reply links count
retained messages referring to a source message in the selected portfolio. Counts
include only retained state, not evicted history. No bodies or message IDs are disclosed.

Target collisions report instance-wide session existence and portfolio-local
retained target message count. Simulated sessions are global; a collision report
is an inventory fact rather than permission to merge users. This report does not
promise an exhaustive collision policy or native migration eligibility.

The operation leaves messages, windows, sessions, pending work, contact knowledge,
checkpoints and live events unchanged. Like other `/_palomar` controls it is outside
Graph authentication; use the existing listener host/origin/network protections.
