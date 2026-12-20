import copy
import io
import os
from pathlib import Path
import subprocess
import sys
import time
import pytest
from palomar_test import Client, ControlError, Server
from palomar_test.terminal import Terminal, text

PHONE = "1000000000000201"
USER = "15551230001"


class FixtureClient:
    def __init__(self):
        self.data = {
            "phone_numbers": {
                PHONE: {"waba_id": "a", "verified_name": "Business"},
                "other": {"waba_id": "b", "verified_name": "Other"},
            },
            "sessions": {USER: {"name": "Ana", "online": True}},
            "messages": [],
        }
        self.writes = []

    def request(self, method, path, body=None):
        if method == "GET":
            return {"data": copy.deepcopy(self.data)}
        self.writes.append((method, path, body))
        return {"success": True}

    def inbound(self, user, body):
        self.writes.append(("inbound", user, body))

    def read(self, user, body):
        self.writes.append(("read", user, body))


def message(number, owner="a", phone=PHONE, body="hello"):
    return {
        "id": str(number),
        "waba_id": owner,
        "phone_number_id": phone,
        "wa_id": USER,
        "direction": "outbound",
        "status": "delivered",
        "body": body,
    }


def test_selected_history_is_bounded_owner_scoped_and_terminal_safe():
    client = FixtureClient()
    client.data["messages"] = [message(i) for i in range(120)] + [
        message(999, "b", "other", "private")
    ]
    output = io.StringIO()
    terminal = Terminal(client, output)
    terminal.select(PHONE, USER)
    assert "Latest 100" in output.getvalue()
    assert "private" not in output.getvalue()
    assert "[delivered] 0:" not in output.getvalue()
    assert "\x1b" not in text("\x1b]52;clipboard\x07\n")
    assert "\\x1b" in text("\x1b[31m")


def test_mutations_revalidate_resources_owner_and_reply_context_without_reset():
    client = FixtureClient()
    client.data["messages"] = [message(1), message(2, "b", "other")]
    terminal = Terminal(client, io.StringIO())
    terminal.select(PHONE, USER)
    terminal.command("/reply 1 hello")
    assert client.writes[-1] == (
        "inbound",
        USER,
        {
            "phone_number_id": PHONE,
            "type": "text",
            "text": {"body": "hello"},
            "context": {"message_id": "1"},
        },
    )
    with pytest.raises(ControlError):
        terminal.command("/reply 2 wrong owner")
    terminal.command("/send /start")
    assert client.writes[-1][2]["text"]["body"] == "/start"
    terminal.command("/read")
    assert client.writes[-1] == ("read", USER, {"phone_number_id": PHONE})
    client.data["phone_numbers"][PHONE]["waba_id"] = "b"
    with pytest.raises(ControlError, match="owner changed"):
        terminal.command("do not send")
    assert terminal.phone is None
    assert len(client.writes) == 3


def test_reset_removes_reply_targets_and_offline_users_cannot_send():
    client = FixtureClient()
    client.data["messages"] = [message(1)]
    terminal = Terminal(client, io.StringIO())
    terminal.select(PHONE, USER)
    client.data["messages"] = []
    with pytest.raises(ControlError):
        terminal.command("/reply 1 stale")
    client.data["sessions"][USER]["online"] = False
    with pytest.raises(ControlError, match="offline"):
        terminal.command("hello")
    del client.data["sessions"][USER]
    with pytest.raises(ControlError):
        terminal.command("hello")
    assert not client.writes


def test_watch_stops_and_connection_failures_do_not_retry_messages():
    client = FixtureClient()
    output = io.StringIO()
    terminal = Terminal(client, output)
    terminal.select(PHONE, USER)

    def interrupted(_):
        raise KeyboardInterrupt()

    terminal.watch(interrupted)
    assert "Watch stopped" in output.getvalue()

    def failed():
        raise ControlError("Unavailable")

    terminal.state = failed
    terminal.watch(lambda _: None)
    assert "no message was retried" in output.getvalue()
    assert not client.writes


def test_help_and_exit_do_not_mutate_state_and_input_validation_is_explicit():
    client = FixtureClient()
    terminal = Terminal(client, io.StringIO())
    assert terminal.command("/help")
    assert not terminal.command("/quit")
    assert not client.writes
    with pytest.raises(ControlError):
        terminal.command("/use missing")
    with pytest.raises(ControlError):
        terminal.command("hello")
    with pytest.raises(ControlError):
        terminal.command("/unknown")


def binary_path(request):
    return str(
        Path(
            request.config.getoption("--palomar-binary", default=None)
            or os.environ.get("PALOMAR_TEST_BINARY")
            or Path(__file__).resolve().parents[3] / "target/debug/palomar"
        ).resolve()
    )


def test_real_terminal_round_trip_and_exit_preserve_the_attached_server(request):
    binary = binary_path(request)
    with Server(binary) as owned:
        output = io.StringIO()
        terminal = Terminal(owned.client, output)
        terminal.select(PHONE, USER)
        terminal.command("Customer from terminal")
        terminal.command("/read")
        assert not terminal.command("/quit")
        assert any(
            m["body"] == "Customer from terminal" for m in owned.client.messages()
        )
        assert owned.client.request("GET", "/_palomar/health")
        result = subprocess.run(
            [
                sys.executable,
                "-m",
                "palomar_test.terminal",
                "--base-url",
                owned.client.base_url,
                "--phone",
                PHONE,
                "--user",
                USER,
                "--once",
            ],
            text=True,
            capture_output=True,
            timeout=10,
            check=True,
        )
        assert "Customer from terminal" in result.stdout
        assert owned.client.request("GET", "/_palomar/health")


def test_malformed_resource_and_message_state_is_rejected():
    client = FixtureClient()
    terminal = Terminal(client, io.StringIO())
    client.data["sessions"][USER] = None
    with pytest.raises(ControlError, match="resource shape"):
        terminal.resources()
    client.data["sessions"][USER] = {"name": "Ana", "online": True}
    client.data["messages"] = [{"id": "missing-fields"}]
    with pytest.raises(ControlError, match="message shape"):
        terminal.select(PHONE, USER)
    assert not client.writes


def test_remote_origin_is_rejected_before_terminal_can_connect():
    with pytest.raises(ControlError):
        Client("https://graph.facebook.com")


@pytest.mark.skipif(os.name != "posix", reason="PTYs require POSIX")
def test_scripted_pty_customer_session_and_interrupt_leave_server_running(request):
    import pty
    import signal

    binary = binary_path(request)
    with Server(binary) as owned:
        master, slave = pty.openpty()
        process = subprocess.Popen(
            [
                sys.executable,
                "-m",
                "palomar_test.terminal",
                "--base-url",
                owned.client.base_url,
                "--phone",
                PHONE,
                "--user",
                USER,
            ],
            stdin=slave,
            stdout=slave,
            stderr=slave,
        )
        os.close(slave)
        try:
            os.write(master, b"Hello from PTY\n/quit\n")
            assert process.wait(timeout=10) == 0
            assert any(
                message["body"] == "Hello from PTY"
                for message in owned.client.messages()
            )
            assert owned.client.request("GET", "/_palomar/health")
        finally:
            if process.poll() is None:
                process.kill()
                process.wait(timeout=5)
            os.close(master)
        master, slave = pty.openpty()
        process = subprocess.Popen(
            [
                sys.executable,
                "-m",
                "palomar_test.terminal",
                "--base-url",
                owned.client.base_url,
            ],
            stdin=slave,
            stdout=slave,
            stderr=slave,
        )
        os.close(slave)
        try:
            # Wait for the actual prompt before interrupting, not a timing sleep.
            import select

            deadline = time.monotonic() + 10
            output = b""
            while b"palomar>" not in output:
                remaining = deadline - time.monotonic()
                assert remaining > 0
                assert select.select([master], [], [], remaining)[0]
                output += os.read(master, 4096)
                assert len(output) < 65536
            process.send_signal(signal.SIGINT)
            assert process.wait(timeout=10) == 130
            assert owned.client.request("GET", "/_palomar/health")
        finally:
            if process.poll() is None:
                process.kill()
                process.wait(timeout=5)
            os.close(master)


def test_customer_view_and_reply_targets_exclude_undelivered_business_messages():
    client = FixtureClient()
    queued = message(1, body="not received yet")
    queued["status"] = "sent"
    client.data["messages"] = [queued]
    output = io.StringIO()
    terminal = Terminal(client, output)
    terminal.select(PHONE, USER)
    assert "not received yet" not in output.getvalue()
    with pytest.raises(ControlError, match="Reply target"):
        terminal.command("/reply 1 too early")
    assert not client.writes
    queued["status"] = "delivered"
    terminal.refresh()
    assert "not received yet" in output.getvalue()
    terminal.command("/reply 1 now received")
    assert client.writes[-1][2]["context"]["message_id"] == "1"
