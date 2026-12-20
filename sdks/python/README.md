# Palomar Python test controls

An unpublished Python 3.10+ source package with a standard-library runtime client.
Install the optional pinned pytest dependency in an isolated test environment:

```sh
cargo build --locked
python3 -m venv local/tmp/venvs/test-controls
local/tmp/venvs/test-controls/bin/python -m pip install -e 'sdks/python[test]'
local/tmp/venvs/test-controls/bin/python -m pytest sdks/python \
  --palomar-binary="$PWD/target/debug/palomar"
```

Installation registers `palomar` and `palomar_server` pytest fixtures. Each test
gets an owned loopback process, fresh strict-mode credentials and an OS-assigned
port. `--palomar-binary` (or the explicit `PALOMAR_TEST_BINARY` environment variable)
selects the binary. No existing server, profile or persistence is discovered.
The `palomar_token` and `palomar_app_secret` fixtures expose fresh synthetic
credentials for configuring the bot under test and checking callback HMACs.
Standalone servers also accept explicit `token=` and `app_secret=` inputs.

```python
def test_bot(palomar):
    palomar.inbound("15551230001", {"text": {"body": "Customer asks"}})
    inbound = palomar.wait_for_message(lambda m: m["direction"] == "inbound")
    assert inbound["body"] == "Customer asks"
```

Without pytest, use `with Server(binary) as server:` and `server.client`. Startup
waits for real health and failed startup/assertions trigger bounded cleanup.
`stop()` is idempotent. `Client(base_url, token=...)` attaches explicitly without
resetting or owning the supplied instance. Connections require literal loopback
HTTP origins and do not use proxy environment variables or follow redirects.

The synchronous client wraps inbound/read/play, Flow actions, diagnostics and
explicit reset, and permits explicit versioned Graph JSON calls. Payloads,
responses, deadlines and consumed-ID bookkeeping are bounded. HTTP/protocol
errors omit raw responses and credentials. Binary upload and async clients are
outside this initial surface.

Message/webhook expectations consume matching retained IDs once per client, with
thread-safe bookkeeping pruned to the retained window. Predicates run without
holding the bookkeeping lock. Status waits observe exact current state, so they
can miss intermediate transitions or evicted/reset history. No complete-history,
SSE replay or virtual-time behavior is implied. Use owner-specific predicates on
shared attached instances. A `threading.Event` cancels expectation polling;
an in-flight request remains bounded by its own deadline.

Owned processes support manual business time; see [testing controls](../../docs/testing.md#manual-business-time). Advance or drain explicitly through `request`; polling does not advance time.

## Terminal customer simulator

Install this package, start Palomar separately, then run `palomar-simulator` (or
`python -m palomar_test.terminal`). The client attaches only to a literal loopback
HTTP origin and never resets or stops the server.

```sh
palomar-simulator --base-url http://127.0.0.1:4590
# Read-only noninteractive snapshot:
palomar-simulator --phone 1000000000000201 --user 15551230001 --once
```

Use `/list`, `/use PHONE_ID WA_ID`, `/refresh`, `/watch`, `/read`,
`/reply MESSAGE_ID TEXT`, `/online on|off` and `/quit`. Plain text sends as the
selected simulated user; `/send /start` sends a literal slash command. `/online`
changes that user across business numbers. Mutations revalidate current resources
and owner; missing resources or changed ownership require reselection.

The line-oriented interface works with ordinary stdin, screen readers and pipes,
without a curses dependency, raw terminal mode or ANSI screen control. Display is
bounded to 100 messages and 512 printable characters per body. Business messages
appear only after delivery, as in the browser simulator; control sequences
are escaped. History reflects retained snapshots, not a complete archive. `/watch`
polls fresh snapshots once per second; Ctrl-C returns to the prompt. After a
connection failure, use `/refresh` to reconnect. Sends are never automatically
retried, and no SSE replay guarantee is implied. EOF or Ctrl-C at the main prompt
leaves the server running. No real account or credential profiles are discovered.
