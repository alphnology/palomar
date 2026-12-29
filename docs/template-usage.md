# Retained local template usage

`GET /_palomar/template-usage` summarizes observed outbound template transitions
from retained status journals. This local control is outside Graph authentication
and follows existing listener protections. It is not native Meta analytics or billing.

```sh
curl -s 'http://localhost:4590/_palomar/template-usage?waba_id=1000000000000101&start=1700000000&end=1700086400'
```

`waba_id`, `start` and `end` are required. Timestamps are unsigned Unix seconds;
start is inclusive, end exclusive. The range must be nonempty and at most 31 days.
Optional `phone_number_id` must belong to the WABA. Unknown parameters, owners,
phones and invalid bounds fail explicitly.

The response identifies `scope: retained_local_template_status_observations`,
`observed_at`, selected owner/filter and bounds, `coverage` and grouped `data`.
Rows contain `template_id`, `name`, `language`, lowercase `category`, and counts
`sent`, `delivered`, `read`, `failed`, `recovery_observations`. Template identity is
frozen at message acceptance; later edits/deletion do not reinterpret history.
Only actual journal observations within the range count; accepted/played entries
are excluded. Recovery observations are separate from outbound failures. No recipient,
message ID, parameters or body content is returned. Queries do not change state.

`coverage.complete_history` is always false because retention, clearing and restore
can remove observations. `selected_retained_messages` counts matching retained
outbound template messages, including those with no observations in the interval.
`messages_without_journal` and `messages_with_partial_journal` describe those selected
messages. Missing transitions are never inferred from current status. There are
no clicks, costs, timezone/day buckets or native analytics claims.

A maximum of 128 distinct frozen template groups with observations in the interval
is allowed. Exceeding it fails rather than truncating; select a phone or shorten
the range. Reset clears messages. Restore uses only journals actually present in
the checkpoint; legacy messages without journals remain uncounted. No separate
analytics store is persisted.
