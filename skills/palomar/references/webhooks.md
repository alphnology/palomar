# Webhooks

## Registering a callback

The quickest route is the control API. It runs Meta's handshake: a `GET` with
`hub.mode=subscribe`, `hub.verify_token` and a ten-digit `hub.challenge`. The receiver
must answer `200` with the challenge as the body, or the callback isn't saved.

```sh
curl -X PUT -H 'Content-Type: application/json' http://127.0.0.1:4590/_palomar/webhook \
  -d '{"scope":"app","callback_url":"http://127.0.0.1:3000/webhook","verify_token":"emulator-verify-token","fields":["messages"]}'
```

- **`scope`:** `app`, `waba` (with `waba_id`) or `phone` (with `phone_number_id`).
- **Clearing a scope:** send an empty `callback_url`.
- **`fields: []`:** keeps captures in the journal but stops sending them.

The Graph route works too, for code that registers itself:

```sh
curl -H 'Authorization: Bearer EMULATOR_TOKEN' -H 'Content-Type: application/json' \
  http://127.0.0.1:4590/v26.0/1000000000000001/subscriptions \
  -d '{"object":"whatsapp_business_account","callback_url":"http://127.0.0.1:3000/webhook","verify_token":"emulator-verify-token","fields":"messages"}'
curl -X POST -H 'Authorization: Bearer EMULATOR_TOKEN' \
  http://127.0.0.1:4590/v26.0/1000000000000101/subscribed_apps
```

Message events go to the first callback that's set, in this order:
1. phone override;
2. WABA override;
3. app callback.

Template status and account events always go to the app callback, as on Meta.

## Verifying signatures

Every POST carries `X-Hub-Signature-256: sha256=<hex>`. The value is the HMAC-SHA256 of
the raw body, keyed with the app secret (`emulator-app-secret` unless
`PALOMAR_APP_SECRET` is set). Compare the HMAC over the bytes exactly as received, and
use a constant-time comparison.

```python
import hashlib, hmac
def valid(body: bytes, header: str, secret=b"emulator-app-secret") -> bool:
    expected = "sha256=" + hmac.new(secret, body, hashlib.sha256).hexdigest()
    return hmac.compare_digest(expected, header or "")
```

`examples/webhook-receiver.mjs` in the Palomar repo is a dependency-free receiver. It
verifies both the handshake and signatures, and prints each payload.

## Delivery, retries and the journal

- **What counts as success:** any `2xx`.
- **Retries:** network errors, timeouts, `408`, `429` and `5xx` are retried with
  backoff. There are 3 attempts by default (`--webhook-max-attempts`, 1–5), each with a
  3 s timeout.
- **What fails at once:** any other status. Redirects are not followed.
- **The journal:** `GET /_palomar/webhooks` keeps the latest 256 captures. Each has its
  exact body, its signature, its state, and up to 16 attempts.
  - States: `pending`, `sending`, `retrying`, `delivered`, `failed`, `no_endpoint`,
    `not_subscribed` and `queue_full`.
- **Redelivery:** `POST /_palomar/webhooks/{id}/redeliver` resends the original body and
  signature. Receivers should deduplicate on message ID.

## What arrives

The payloads follow Meta's shapes:
- **Inbound messages:** `entry[].changes[].value.messages[]` with `contacts[]`.
- **Statuses:** `value.statuses[]`, going `sent`, `delivered`, `read`, or `failed` with
  `errors[]`.
  - `sent` and `delivered` carry a `pricing` object.
  - Statuses include business-scoped user IDs (`user_id`, `recipient_user_id`).
- **Templates:** `message_template_status_update` when a template is reviewed.

To fire a sample event without real traffic, use the **Test** action on the portal's
Webhooks page.
