#!/usr/bin/env python3
"""Synthetic inspector contracts; no fixture claims to be a native Meta capture."""
import copy
import importlib.util
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

SCRIPT = Path(__file__).with_name("inspect-pricing-status.py")
SPEC = importlib.util.spec_from_file_location("pricing_inspector", SCRIPT)
TOOL = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(TOOL)


def envelope(statuses, owner="private-owner", phone="private-phone"):
    return {"object": "whatsapp_business_account", "entry": [{"id": owner, "changes": [{
        "field": "messages", "value": {"messaging_product": "whatsapp",
        "metadata": {"phone_number_id": phone}, "contacts": [{"wa_id": "private-contact"}],
        "statuses": statuses}}]}]}


def status(kind, pricing="absent"):
    result = {"id": "private-message", "status": kind, "timestamp": "1798761600",
              "recipient_id": "private-recipient", "biz_opaque_callback_data": "private-callback"}
    if pricing != "absent":
        result["pricing"] = pricing
    return result


def inspect(value):
    return TOOL.inspect(value, "v26.0", "v24.0", "synthetic")


class PricingStatusTests(unittest.TestCase):
    def test_preserves_order_null_absence_and_objects_without_choosing_a_rule(self):
        report = inspect(envelope([status("read"), status("sent", None),
                                   status("delivered", {"billable": False, "subtype": "free_tier"})]))
        observations = report["messages"][0]["observations"]
        self.assertEqual([x["status"] for x in observations], ["read", "sent", "delivered"])
        self.assertEqual([x["pricing"] for x in observations], ["absent", "null", "object"])
        self.assertEqual(observations[2]["pricing_fields"], ["billable", "subtype"])
        self.assertEqual(report["placement_conclusion"], "not_inferred")
        self.assertFalse(report["source_authenticated"])

    def test_batches_retries_and_owner_boundaries_are_separate(self):
        sent = status("sent", {"type": "regular"})
        report = inspect([envelope([sent]), envelope([sent, status("read")]),
                          envelope([sent], owner="another-owner"),
                          envelope([sent], phone="another-phone")])
        self.assertEqual(report["status_records"], 5)
        self.assertEqual(len(report["messages"]), 3)
        observed = report["messages"][0]["observations"]
        self.assertEqual([x["duplicate_status_record"] for x in observed], [False, True, False])

    def test_report_excludes_identifiers_content_unknown_field_names_and_values(self):
        result = inspect(envelope([status("delivered", {"type": "private-pricing-value",
                                                       "private-extra-key": "private-extra-value"})]))
        self.assertNotIn("private", json.dumps(result))
        self.assertEqual(result["messages"][0]["observations"][0]["unknown_pricing_fields"], 1)

    def test_missing_statuses_are_not_treated_as_successful_evidence(self):
        for invalid in [{}, [], envelope([]), {"object": "page", "entry": []}]:
            with self.subTest(invalid=invalid), self.assertRaises(ValueError):
                inspect(invalid)

    def test_inbound_and_other_fields_do_not_create_fake_status_records(self):
        inbound = envelope([status("sent")])
        value = inbound["entry"][0]["changes"][0]["value"]
        del value["statuses"]
        value["messages"] = [{"id": "inbound-private-id"}]
        other = copy.deepcopy(inbound)
        other["entry"][0]["changes"][0]["field"] = "calls"
        report = inspect([other, inbound, envelope([status("failed")])])
        self.assertEqual(report["status_records"], 1)
        self.assertEqual(report["messages"][0]["observations"][0]["status"], "failed")

    def test_malformed_status_ownership_and_limits_are_rejected(self):
        for changes in [{"timestamp": 123}, {"status": []}, {"id": ""}, {"pricing": False}]:
            item = status("sent")
            item.update(changes)
            with self.subTest(changes=changes), self.assertRaises(ValueError):
                inspect(envelope([item]))
        with self.assertRaises(ValueError):
            inspect(envelope([status("sent")] * (TOOL.MAX_STATUSES + 1)))
        with self.assertRaises(ValueError):
            TOOL.inspect(envelope([status("sent")]), "26", "v26.0", "native")

    def test_cli_reads_only_and_rejects_private_bad_input_without_echoing_it(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "private-capture.json"
            path.write_text(json.dumps(envelope([status("sent")])))
            before = path.read_bytes()
            args = [sys.executable, str(SCRIPT), str(path), "--graph-version", "v26.0",
                    "--webhook-version", "v26.0", "--source", "native"]
            result = subprocess.run(args, capture_output=True, text=True)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(path.read_bytes(), before)
            self.assertFalse(json.loads(result.stdout)["source_authenticated"])
            for invalid in [b'private-secret-not-json', b' ' * (TOOL.MAX_BYTES + 1),
                            b'{"private":1,"private":2}', b'{"private":NaN}']:
                path.write_bytes(invalid)
                result = subprocess.run(args, capture_output=True, text=True)
                self.assertNotEqual(result.returncode, 0)
                self.assertEqual(result.stdout, "")
                self.assertNotIn("private", result.stderr)


if __name__ == "__main__":
    unittest.main()
