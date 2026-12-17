import json
import os
from pathlib import Path
import signal
import sys
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import pytest
from palomar_test import Client, ControlError, Server


BINARY = str(Path(os.environ.get("PALOMAR_TEST_BINARY", Path(__file__).resolve().parents[3] / "target/debug/palomar")).resolve())


def test_rejects_remote_or_credential_bearing_destinations():
    for url in ["https://graph.facebook.com", "http://localhost:4590", "http://example.com", "http://127.0.0.1/a", "http://user:secret@127.0.0.1", "http://127.0.0.1?token=secret", "http://127.0.0.1:0"]:
        with pytest.raises(ControlError):
            Client(url)
    client = Client("http://127.0.0.1:1")
    for path in ["https://example.com", "//example.com", "/other", "/_palomar/../health", "/_palomar/%2e%2e/health"]:
        with pytest.raises(ControlError):
            client.request("GET", path)


def test_real_round_trip_expectations_status_webhook_and_reset():
    with Server(BINARY) as owned:
        client = owned.client
        client.inbound("15551230001", {"text": {"body": "Customer asks"}})
        inbound = client.wait_for_message(lambda m: m["direction"] == "inbound" and m["body"] == "Customer asks")
        response = client.request("POST", "/v26.0/1000000000000201/messages", {
            "messaging_product": "whatsapp", "to": "15551230001", "type": "text", "text": {"body": "Bot replies"}})
        assert client.wait_for_status(response["messages"][0]["id"], "delivered")["body"] == "Bot replies"
        assert client.wait_for_webhook(lambda c: json.loads(c["body"])["entry"][0]["changes"][0]["value"].get("messages", [{}])[0].get("text", {}).get("body") == "Customer asks")["status"] == "no_endpoint"
        with pytest.raises(ControlError, match="deadline"):
            client.wait_for_message(lambda m: m["id"] == inbound["id"], timeout=.08, poll=.005)
        cancel = threading.Event()
        cancel.set()
        with pytest.raises(ControlError, match="cancelled"):
            client.wait_for_message(lambda _: True, cancel=cancel)
        assert client.diagnostics()["callback_reachability"] == "unknown"
        client.reset()
        assert client.messages() == []
    owned.stop()


def test_instances_attach_and_exception_teardown_are_isolated():
    with Server(BINARY) as first, Server(BINARY) as second:
        assert first.client.base_url != second.client.base_url
        first.client.inbound("15551230001", {"text": {"body": "Only first"}})
        attached = Client(first.client.base_url)
        assert len(attached.messages()) == 1
        assert second.client.messages() == []
        second.client.reset()
        assert len(attached.messages()) == 1
    pid = None
    with pytest.raises(AssertionError, match="synthetic"):
        with Server(BINARY) as server:
            pid = server.pid
            raise AssertionError("synthetic test failure")
    with pytest.raises(ProcessLookupError):
        os.kill(pid, 0)


def test_request_deadlines_shapes_and_error_messages_are_bounded_and_redacted():
    mode = ["error"]
    release = threading.Event()

    class Handler(BaseHTTPRequestHandler):
        def do_GET(self):
            if mode[0] == "hang":
                release.wait(2)
                return
            self.send_response(401 if mode[0] == "error" else 200)
            self.end_headers()
            self.wfile.write(b"private-token private-body" if mode[0] == "error" else b'{"data":[{"id":"only-id"}]}')

        def log_message(self, *_):
            pass

    http = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    thread = threading.Thread(target=http.serve_forever, daemon=True)
    thread.start()
    try:
        client = Client(f"http://127.0.0.1:{http.server_port}", token="private-token")
        with pytest.raises(ControlError) as error:
            client.request("GET", "/health")
        assert error.value.status == 401
        assert "private-" not in str(error.value)
        assert "private-token" not in repr(client)
        mode[0] = "shape"
        with pytest.raises(ControlError, match="shape"):
            client.messages()
        mode[0] = "hang"
        with pytest.raises(ControlError, match="deadline"):
            client.request("GET", "/health", timeout=.03)
    finally:
        release.set()
        http.shutdown()
        http.server_close()
        thread.join(timeout=1)


def test_startup_failure_and_unready_process_are_cleaned_up(tmp_path):
    with pytest.raises(ControlError, match="could not start"):
        Server(tmp_path / "missing").start()
    fake, pidfile = tmp_path / "unready", tmp_path / "pid"
    fake.write_text(f"#!{sys.executable}\nimport os,time\nopen({str(pidfile)!r},'w').write(str(os.getpid()))\ntime.sleep(30)\n")
    fake.chmod(0o700)
    with pytest.raises(ControlError, match="startup deadline"):
        Server(fake, startup_timeout=.2).start()
    with pytest.raises(ProcessLookupError):
        os.kill(int(pidfile.read_text()), 0)


def test_fixture_runs_and_teardown_survives_a_failed_assertion(pytester, tmp_path):
    pidfile = tmp_path / "owned-pid"
    pytester.makepyfile(f'''
        from pathlib import Path
        def test_round_trip(palomar):
            palomar.inbound("15551230001", {{"text": {{"body": "fixture"}}}})
            assert palomar.wait_for_message(lambda m: m["body"] == "fixture")["direction"] == "inbound"
        def test_assertion_failure(palomar_server):
            Path({str(pidfile)!r}).write_text(str(palomar_server.pid))
            assert False, "intentional teardown check"
    ''')
    result = pytester.runpytest_subprocess("--palomar-binary", BINARY)
    result.assert_outcomes(passed=1, failed=1)
    with pytest.raises(ProcessLookupError):
        os.kill(int(pidfile.read_text()), 0)


def test_owned_manual_time_drains_domain_work():
    with Server(BINARY, manual_time=True, time_origin_seconds=1000) as owned:
        client = owned.client
        assert client.request("GET", "/_palomar/time")["wall_seconds"] == 1000
        client.request("POST", "/v26.0/1000000000000201/messages", {
            "messaging_product": "whatsapp", "to": "15551230001", "type": "text", "text": {"body": "manual"}})
        drained = client.request("POST", "/_palomar/time/drain", {})
        assert drained["completed"] is True
        assert drained["elapsed_ms"] == 200
        assert client.messages()[0]["status"] == "delivered"
    with pytest.raises(ControlError):
        Server(BINARY, time_origin_seconds=1000)
