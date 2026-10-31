"""Harness checks need only Python's standard library and the built Palomar binary."""

import json
import sys
import tempfile
from pathlib import Path
import unittest
from unittest.mock import patch
import urllib.error
import urllib.request

from palomar import PHONE, Palomar, expected_user_id, target
from run import save_report


class RoutingTests(unittest.TestCase):
    def test_only_the_sdk_graph_origin_and_palomar_media_urls_are_accepted(self):
        self.assertEqual(target("https://graph.facebook.com/v26.0/123?fields=id", 4590),
                         "/v26.0/123?fields=id")
        self.assertEqual(target("http://127.0.0.1:4590/_media/123?signature=abc", 4590),
                         "/_media/123?signature=abc")
        for url in ("https://example.com/v26.0/123", "http://graph.facebook.com/v26.0/123",
                    "https://graph.facebook.com/v25.0/123", "https://graph.facebook.com:443/v26.0/123",
                    "https://user@graph.facebook.com/v26.0/123",
                    "https://graph.facebook.com/v26.0/123#fragment", "//graph.facebook.com/v26.0/123",
                    "http://127.0.0.1:4591/_media/123", "http://localhost:4590/_media/123",
                    "http://127.0.0.1:4590/_palomar/reset", "http://user@127.0.0.1:4590/_media/123",
                    "https://graph.facebook.com/v26.0/../_palomar/reset",
                    "http://127.0.0.1:4590/_media/./../_palomar/state"):
            with self.subTest(url=url), self.assertRaises(ValueError):
                target(url, 4590)

    def test_expected_user_ids_match_the_server_contract_fixture(self):
        self.assertEqual(expected_user_id("1000000000000000", "15551230001"),
                         "US.01002758161833993199")

    def test_report_atomically_replaces_previous_outcome(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "nested/report.json"
            save_report(path, {"status": "passed"})
            save_report(path, {"status": "failed", "error": "ImportError"})
            self.assertEqual(json.loads(path.read_text())["status"], "failed")
            self.assertEqual(list(path.parent.iterdir()), [path])


class ProcessTests(unittest.TestCase):
    def test_each_context_starts_a_fresh_strict_instance_and_stops_it(self):
        for _ in range(2):
            with Palomar() as palomar:
                request = urllib.request.Request(f"{palomar.base}/v26.0/{PHONE}")
                with self.assertRaises(urllib.error.HTTPError) as rejected:
                    palomar.http.open(request, timeout=5)
                self.assertEqual(rejected.exception.code, 401)
                self.assertEqual(palomar.control("GET", "/_palomar/conversations")["data"], [])
                palomar.control("POST", "/_palomar/sessions/15551230001/messages",
                                {"text": {"body": "isolation"}})
            self.assertIsNotNone(palomar.process.poll())

    def test_control_requests_bypass_environment_proxies(self):
        with patch.dict("os.environ", {"http_proxy": "http://127.0.0.1:1",
                                      "HTTP_PROXY": "http://127.0.0.1:1",
                                      "no_proxy": "", "NO_PROXY": ""}):
            with Palomar() as palomar:
                self.assertEqual(palomar.control("GET", "/_palomar/conversations")["data"], [])
                palomar.control("POST", "/_palomar/sessions/15551230001/messages",
                                {"text": {"body": "direct loopback"}})
                messages = palomar.control("GET", "/_palomar/conversations")["data"]
                self.assertEqual(messages[0]["body"], "direct loopback")

    def test_startup_timeout_stops_a_silent_process(self):
        with tempfile.TemporaryDirectory() as directory:
            executable = Path(directory) / "silent"
            executable.write_text(f"#!{sys.executable}\nimport time\ntime.sleep(60)\n")
            executable.chmod(0o700)
            server = Palomar(executable, timeout=0.2)
            with self.assertRaises(TimeoutError):
                server.__enter__()
            self.assertIsNotNone(server.process.poll())


if __name__ == "__main__":
    unittest.main()
