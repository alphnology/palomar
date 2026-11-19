# Recipes

## A pytest loop

This starts one Palomar per test session, resets it for each test, and waits on state
instead of sleeping.

```python
import json, subprocess, time, urllib.request
import pytest

BASE = "http://127.0.0.1:4590"
PHONE = "1000000000000201"
TOKEN = "EMULATOR_TOKEN"

def call(method, path, body=None, token=None):
    data = json.dumps(body).encode() if body is not None else None
    req = urllib.request.Request(BASE + path, data=data, method=method)
    req.add_header("Content-Type", "application/json")
    if token:
        req.add_header("Authorization", f"Bearer {token}")
    with urllib.request.urlopen(req, timeout=10) as res:
        return json.load(res)

def wait_for(predicate, timeout=5.0):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        if (found := predicate()):
            return found
        time.sleep(0.05)
    raise AssertionError("condition not met in time")

@pytest.fixture(scope="session")
def palomar():
    proc = subprocess.Popen(["palomar"])  # or ["cargo", "run", "--locked"] in a checkout
    wait_for(lambda: call("GET", "/health")["status"] == "ok", timeout=60)
    yield
    proc.terminate()

@pytest.fixture(autouse=True)
def clean(palomar):
    call("POST", "/_palomar/reset")

def messages():
    return call("GET", "/_palomar/conversations")["data"]

def test_business_message_is_delivered():
    sent = call("POST", f"/v26.0/{PHONE}/messages", {
        "messaging_product": "whatsapp", "to": "15551230001",
        "type": "text", "text": {"body": "Your order shipped"},
    }, token=TOKEN)
    wamid = sent["messages"][0]["id"]
    wait_for(lambda: any(m["id"] == wamid and m["status"] == "delivered" for m in messages()))
```

For a bot that listens on a webhook: start the bot and register its URL (see
webhooks.md). Then send an inbound message with
`POST /_palomar/sessions/15551230001/messages` and `wait_for` the bot's outbound reply
in `messages()`.

`--port 0` lets parallel workers each start their own Palomar. Read the address from
the startup summary.

## Node (built-in test runner)

```js
import { test } from "node:test";
import assert from "node:assert/strict";

const base = "http://127.0.0.1:4590";
const json = (method, path, body, token) =>
  fetch(base + path, {
    method,
    headers: {
      "Content-Type": "application/json",
      ...(token && { Authorization: `Bearer ${token}` }),
    },
    body: body && JSON.stringify(body),
  }).then((res) => res.json());

test("a user message reaches the conversation log", async () => {
  await json("POST", "/_palomar/reset");
  await json("POST", "/_palomar/sessions/15551230001/messages", {
    type: "text",
    text: { body: "hi" },
  });
  const { data } = await json("GET", "/_palomar/conversations");
  assert.ok(data.some((m) => m.direction === "inbound" && m.wa_id === "15551230001"));
});
```

## Fault injection

Fail the next two text sends to Ana, asynchronously (accepted, then a `failed` status
webhook):

```sh
curl -H 'Content-Type: application/json' http://127.0.0.1:4590/_palomar/faults \
  -d '{"recipient":"15551230001","message_type":"text","mode":"async","code":131049,"count":2}'
```

- **`mode`:** `sync` makes the Graph call itself return an error; `async` accepts the
  message and fails it later.
- **`message_type`:** `text` (the default), `template`, `image`, `document`, `audio`,
  `video` or `sticker`.
- **Clearing rules:** `DELETE /_palomar/faults`.

Use it to test retry, backoff and user-facing error paths.

## Templates

1. Create the template with `POST /v26.0/1000000000000101/message_templates`, as with
   Meta. It's approved after about a second; poll `GET /_palomar/templates`, or wait for
   `message_template_status_update`.
2. Send it with `type:"template"`, `template:{name, language:{code}, components}`.

Wrong parameter counts or formats return Meta's `132000` or `132012` errors.

## Media

- **By uploaded ID:** upload with `POST /v26.0/{phone}/media` (multipart `file`,
  `messaging_product=whatsapp`), then send `{"type":"image","image":{"id":"…"}}`.
- **By link:** send `{"type":"image","image":{"link":"http://127.0.0.1:8000/cat.png"}}`.
  Palomar downloads the file and checks its type and bytes before sending. A failure
  arrives as a `failed` status with `131053`.

## Testing offline users and read receipts

- **Offline:** `PATCH /_palomar/sessions/15551230001` with `{"online":false}` holds
  messages at `sent`. Set it back to `true` to deliver them.
- **Reads:** `POST /_palomar/sessions/15551230001/read` marks delivered messages read.
  To make every delivered message read automatically, start Palomar with
  `--auto-read`, or `PUT /_palomar/settings` with `{"auto_read":true}`.
