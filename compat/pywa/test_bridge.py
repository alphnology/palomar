"""Harness checks need only Python's standard library and the built Rust example."""

import json
import subprocess
import sys
import tempfile
from pathlib import Path
import unittest

from bridge import BODY_LIMIT, Bridge, FRAME_LIMIT, PHONE, ROOT, route
from run import save_report


class RoutingTests(unittest.TestCase):
    def test_only_graph_v26_and_our_media_authority_are_accepted(self):
        self.assertEqual(route("https://graph.facebook.com/v26.0/123?fields=id"),
                         "/v26.0/123?fields=id")
        self.assertEqual(route("http://localhost:4590/_media/123?signature=abc"),
                         "/_media/123?signature=abc")
        self.assertEqual(route("http://127.0.0.1:4590/_media/123?signature=abc"),
                         "/_media/123?signature=abc")
        for url in ("https://example.com/v26.0/123", "http://graph.facebook.com/v26.0/123",
                    "https://graph.facebook.com/v25.0/123", "https://graph.facebook.com:443/v26.0/123",
                    "https://user@graph.facebook.com/v26.0/123", "http://localhost:4590/_palomar/reset",
                    "https://graph.facebook.com/v26.0/123#fragment", "//graph.facebook.com/v26.0/123",
                    "http://127.0.0.1:4591/_media/123", "http://127.0.0.2:4590/_media/123",
                    "http://127.0.0.1:4590/_palomar/reset", "http://user@127.0.0.1:4590/_media/123"):
            with self.subTest(url=url), self.assertRaises(ValueError):
                route(url)

    def test_report_atomically_replaces_previous_outcome(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "nested/report.json"
            save_report(path, {"status": "passed"})
            save_report(path, {"status": "failed", "error": "ImportError"})
            self.assertEqual(json.loads(path.read_text())["status"], "failed")
            self.assertEqual(list(path.parent.iterdir()), [path])


class BridgeTests(unittest.TestCase):
    def test_real_router_enforces_auth_and_state_is_fresh_per_process(self):
        for _ in range(2):
            with Bridge() as bridge:
                path = "/v26.0/" + PHONE
                rejected = bridge.request("GET", path, [("host", "localhost:4590")])
                self.assertEqual(rejected["status"], 401)
                self.assertEqual(json.loads(bytes(rejected["body"]))["error"]["code"], 190)
                self.assertEqual(bridge.control("GET", path)["id"], PHONE)
                self.assertEqual(bridge.control("GET", "/_palomar/conversations")["data"], [])
                bridge.control("POST", "/v26.0/" + PHONE + "/messages", {
                    "messaging_product": "whatsapp", "to": "15551230001", "type": "text",
                    "text": {"body": "bridge isolation"}})

    def test_oversized_body_is_rejected_before_writing(self):
        with Bridge() as bridge:
            with self.assertRaises(ValueError):
                bridge.request("POST", "/", body=b"a" * (BODY_LIMIT + 1))
            self.assertEqual(bridge.control("GET", "/v26.0/" + PHONE)["id"], PHONE)

    def test_rust_rejects_oversized_and_incomplete_frames(self):
        executable = ROOT / "target/debug/examples/compat_bridge"
        for frame in (b"x" * (FRAME_LIMIT + 1), b'{}'):
            completed = subprocess.run([str(executable)], input=frame, capture_output=True, timeout=15)
            self.assertNotEqual(completed.returncode, 0)
            self.assertEqual(completed.stdout, b"")

    def test_timeout_kills_a_stuck_child(self):
        with tempfile.TemporaryDirectory() as directory:
            executable = Path(directory) / "stuck"
            executable.write_text(f"#!{sys.executable}\nimport sys\nsys.stdin.buffer.read()\n")
            executable.chmod(0o700)
            with self.assertRaises(TimeoutError):
                with Bridge(executable, timeout=0.1) as bridge:
                    bridge.request("GET", "/")
            self.assertIsNotNone(bridge.process.poll())


if __name__ == "__main__":
    unittest.main()
