# Local Coexistence fixtures

These `/_palomar` controls expose the existing Coexistence domain state machine.
They are local tooling outside Graph authentication, subject to existing host/origin
and network protections. They do not import contacts/history, emit SMB App Data
webhooks or implement native Graph sync. Messaging and billing state do not change.

Create a fixture for an existing phone:

```sh
curl -s http://localhost:4590/_palomar/coexistence-fixtures \
  -H 'Content-Type: application/json' \
  -d '{"phone_number_id":"1000000000000201","eligibility":"confirmed","history_consent":"shared"}'
```

Eligibility must be explicitly `confirmed`; consent is `shared` or `declined`.
Owner IDs are derived from the existing phone. Responses identify
`scope: local_coexistence_fixture` and `data`, an exportable domain snapshot.
Unknown parameters fail explicitly.

| Method and path | Behavior |
| --- | --- |
| `POST /_palomar/coexistence-fixtures` | Create or explicitly restore a fixture |
| `GET /_palomar/coexistence-fixtures/{phone}` | Read its snapshot |
| `DELETE /_palomar/coexistence-fixtures/{phone}` | Remove it, including after phone deletion |
| `POST /_palomar/coexistence-fixtures/{phone}/actions` | Apply an action below |

| JSON body | Result |
| --- | --- |
| `{"action":"request_sync","kind":"contacts"}` | Start contacts sync; return `request_id` |
| `{"action":"request_sync","kind":"history"}` | Start history sync, or fail with declined history consent |
| `{"action":"complete_sync","request_id":"<id>"}` | Complete this fixture's pending job |
| `{"action":"fail_sync","request_id":"<id>"}` | Fail this fixture's pending job |
| `{"action":"offboard"}` | Disconnect and cancel pending jobs |
| `{"action":"reconnect","eligibility":"confirmed","history_consent":"shared"}` | Begin a fresh connection generation |

Each sync type can be requested once per generation, before the 24-hour deadline
(exclusive). Completed, foreign or stale jobs cannot complete. Offboarding and
reconnection invalidate old tickets. Clock regressions are rejected.

Fixtures are ephemeral: reset and checkpoint restore clear them; normal checkpoints
exclude them. For explicit restore, delete an existing fixture then POST
`{"phone_number_id":"<phone>","snapshot":<previous data object>}`. Owner and time
are validated; pending jobs become failed with `Recovery` and are not replayed.
Reconnect to start a fresh cycle. The store retains at most 64 fixtures and prunes
deleted-phone fixtures on creation. Native OAuth/SMB wire contracts remain unsupported.
