# Control API (`/_palomar`)

Local, unauthenticated administration endpoints. They drive the simulated user side and
inspect the emulator. Bodies are JSON or form-encoded; errors use the Graph envelope.

## Simulated users

| Call | Body | Effect |
|---|---|---|
| `GET /_palomar/sessions` | | List users |
| `POST /_palomar/sessions` | `{"wa_id":"15551230003","name":"Cleo","online":true}` | Create a user (`online` is optional) |
| `PATCH /_palomar/sessions/{wa_id}` | `{"name":"Cleo B."}` or `{"online":false}` | Rename, or change online status (one per request) |
| `DELETE /_palomar/sessions/{wa_id}` | | Delete; refused while its messages are still pending |
| `POST /_palomar/sessions/{wa_id}/read` | | Mark the user's delivered business messages read |

Users need a phone number whose calling code maps to a country (`+1`, `+44`, …).

## Inbound messages (user → business)

`POST /_palomar/sessions/{wa_id}/messages`. The user must be online. Add
`"phone_number_id"` to choose the business number (the seeded one by default), and
`"context":{"message_id":"wamid…"}` to reply to a specific message.

```json
{"type":"text","text":{"body":"Hi"}}
{"type":"location","location":{"latitude":19.4326,"longitude":-99.1332,"name":"Centro"}}
{"type":"image","image":{"id":"<media id>","caption":"receipt"}}
{"type":"interactive","interactive":{"type":"button_reply","button_reply":{"id":"yes","title":"Yes"}},"context":{"message_id":"<outbound id>"}}
{"type":"button","button":{"payload":"STOP","text":"Stop"},"phone_number_id":"1000000000000201","context":{"message_id":"<template message id>"}}
```

- **Media:** a user sends media by uploading it first with
  `POST /_palomar/media?phone_number_id=…` (multipart `file`, optional `type`), then
  sending the returned `id`.
- **Replies to buttons, lists and template quick replies:** these must refer to a
  delivered business message in the same conversation that offered that choice.
- **Contact requests:** `{"type":"share_contact_info","context":{"message_id":…}}`
  answers a delivered `request_contact_info` message with the user's own number.
- **Flows:** a Flow is completed with `type:"flow_completion"`, or step by step through
  `POST /_palomar/flow-messages/{id}` (`action:"open"`, `"submit"`, `"back"`), for
  static and endpoint Flows alike; see
  [Flows](https://github.com/alphnology/palomar/blob/main/docs/flows.md).

## Inspecting state

| Call | Returns |
|---|---|
| `GET /_palomar/state` | Businesses, WABAs, numbers, users, templates and settings (no secrets) |
| `GET /_palomar/conversations` | Every message: user, business number, direction, status and failure |
| `GET /_palomar/webhooks` | Signed captures with their delivery attempts |
| `GET /_palomar/requests` | The last 256 API requests (route, status, request ID) |
| `GET /_palomar/templates` | Template records |
| `GET /_palomar/events` | Live Server-Sent Events stream (a snapshot, then changes) |
| `GET /_palomar/health` | Health and version |

## Changing the emulator

| Call | Effect |
|---|---|
| `POST /_palomar/reset` | Reseed everything and cancel pending work |
| `GET`/`PUT /_palomar/settings` | Runtime preferences such as delays, `auto_read` and `auto_read_delay_ms` |
| `POST /_palomar/phone_numbers` | Provision another business number |
| `GET`/`POST /_palomar/wabas`, `/_palomar/businesses` | Manage accounts and businesses |
| `POST /_palomar/templates/{id}/review` | Approve or reject a template by hand |
| `POST /_palomar/phone_numbers/{id}/name_review` | `{"decision":"APPROVED"}` or `{"decision":"REJECTED","rejection_reason":…}` for a requested display name |
| `GET`/`POST`/`DELETE /_palomar/faults` | Fault rules (see recipes) |
| `GET`/`POST /_palomar/credentials` | Issue scoped tokens for `--auth-mode strict` |

Templates created through Graph are approved automatically after
`--template-review-delay-ms` (1000 ms by default), unless Palomar was started with
`--no-auto-review-templates`.
