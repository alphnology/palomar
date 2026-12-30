# Marketing preference fixtures

These local `/_palomar` controls exercise independent stop/resume scenarios using
the existing preference domain model. They do not apply a live user's marketing
policy, emit webhooks or reject/delay real message delivery. Native preference
scope across phones and WABAs remains unresolved.

```sh
curl -s http://localhost:4590/_palomar/preference-fixtures \
  -H 'Content-Type: application/json' \
  -d '{"phone_number_id":"1000000000000201","wa_id":"15551230001","preference":"stop"}'
```

Creation requires an existing phone and simulated user; ownership derives from
the phone. `wa_id` accepts an optional leading plus. Only `stop` and `resume` are
accepted; ranking feedback, parent IDs, spoofed ownership and extra fields fail.
The response returns `scope: local_preference_fixture`, `policy_applied: false`,
`notification_emitted: false` and `data` containing the fixture ID, context and
record. Multiple fixtures for one context remain independent scenarios.

| Method and path | Input and behavior |
| --- | --- |
| `POST /_palomar/preference-fixtures` | Create with the three fields above |
| `GET /_palomar/preference-fixtures/{id}` | Read the fixture |
| `PATCH /_palomar/preference-fixtures/{id}` | `{"preference":"resume"}` or `stop` |
| `DELETE /_palomar/preference-fixtures/{id}` | Remove the fixture |
| `POST /_palomar/preference-fixtures/{id}/preview` | `{"template_id":"<id>"}` |

Changing a preference returns `changed`; repeating an action is locally idempotent
and preserves the transition timestamp. Every successful change request observes
the clock, including repeats; a later clock rewind is rejected. Preview requires
an existing template in the fixture's WABA. A stopped marketing template reports
`would_fail: true` and `failure_code: 131050`; resume or another category reports
false/null. This is an isolated domain prediction, not live enforcement or proof
of native eligibility. Template approval is not evaluated by this preview.

At most 64 ephemeral fixtures are retained. Reset and checkpoint restore clear
them. Session deletion invalidates all its fixtures, even if that number is later
recreated; deleted-asset fixtures are otherwise pruned on creation or can be
removed explicitly. Fixture state is excluded from checkpoints and SSE. No new
Graph authorization boundary is introduced; protect local controls using existing
listener host/origin/network settings.
