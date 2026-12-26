#!/usr/bin/env python3
"""Inspect supplied WhatsApp status captures without inferring a pricing rule.

No network requests or file writes. Identifiers, contacts, callback data and raw
pricing values are excluded from the report. Provenance is declared by the caller;
this utility cannot authenticate a native source or verify a redacted signature.
"""
import argparse
import hashlib
import json
from pathlib import Path
import re
import sys

MAX_BYTES = 2 * 1024 * 1024
MAX_STATUSES = 10_000
STATUSES = {"sent", "delivered", "read", "played", "failed"}
PRICING_FIELDS = {"billable", "pricing_model", "type", "category", "subtype"}


def required_object(value):
    if not isinstance(value, dict):
        raise ValueError("Expected a JSON object.")
    return value


def required_list(value):
    if not isinstance(value, list) or not value:
        raise ValueError("Expected a nonempty JSON array.")
    return value


def identifier(value):
    if not isinstance(value, str) or not value or len(value) > 1024:
        raise ValueError("Missing or invalid status ownership identifier.")
    return value


def inspect(document, graph_version, webhook_version, source):
    for version in (graph_version, webhook_version):
        if not re.fullmatch(r"v[1-9][0-9]*\.0", version):
            raise ValueError("Versions must use the form v26.0.")
    if source not in {"native", "reference", "synthetic"}:
        raise ValueError("Source must be native, reference or synthetic.")
    envelopes = required_list(document) if isinstance(document, list) else [document]
    groups = {}
    observed = 0
    for envelope in envelopes:
        envelope = required_object(envelope)
        if envelope.get("object") != "whatsapp_business_account":
            raise ValueError("Expected a WhatsApp webhook envelope.")
        for entry in required_list(envelope.get("entry")):
            entry = required_object(entry)
            owner = identifier(entry.get("id"))
            for change in required_list(entry.get("changes")):
                change = required_object(change)
                if change.get("field") != "messages":
                    continue
                value = required_object(change.get("value"))
                if "statuses" not in value:
                    continue
                if value.get("messaging_product") != "whatsapp":
                    raise ValueError("Expected WhatsApp status metadata.")
                phone = identifier(required_object(value.get("metadata")).get("phone_number_id"))
                for status in required_list(value["statuses"]):
                    observed += 1
                    if observed > MAX_STATUSES:
                        raise ValueError("Capture exceeds the status limit.")
                    status = required_object(status)
                    message = identifier(status.get("id"))
                    kind = status.get("status")
                    if not isinstance(kind, str) or kind not in STATUSES:
                        raise ValueError("Unrecognized message status.")
                    timestamp = status.get("timestamp")
                    if not isinstance(timestamp, str) or not re.fullmatch(r"[0-9]{1,20}", timestamp):
                        raise ValueError("Expected a decimal-string status timestamp.")
                    pricing = status.get("pricing")
                    if "pricing" not in status:
                        pricing_state = "absent"
                    elif pricing is None:
                        pricing_state = "null"
                    elif isinstance(pricing, dict):
                        pricing_state = "object"
                    else:
                        raise ValueError("Pricing must be absent, null or an object.")
                    key = (owner, phone, message)
                    group = groups.setdefault(key, {"message": f"message-{len(groups) + 1}",
                                                   "observations": [], "seen": set()})
                    # Exact status records distinguish a retry from two different
                    # statuses; hashing is internal and never exposes captured bytes.
                    fingerprint = hashlib.sha256(json.dumps(status, sort_keys=True).encode()).digest()
                    duplicate = fingerprint in group["seen"]
                    group["seen"].add(fingerprint)
                    observation = {"status": kind, "pricing": pricing_state,
                                   "duplicate_status_record": duplicate}
                    if pricing_state == "object":
                        observation["pricing_fields"] = sorted(PRICING_FIELDS.intersection(pricing))
                        observation["unknown_pricing_fields"] = len(set(pricing) - PRICING_FIELDS)
                    group["observations"].append(observation)
    if not observed:
        raise ValueError("No status records found; this is not pricing-placement evidence.")
    return {"declared_source": source, "source_authenticated": False,
            "graph_version": graph_version, "webhook_version": webhook_version,
            "placement_conclusion": "not_inferred", "status_records": observed,
            "messages": [{k: v for k, v in group.items() if k != "seen"}
                         for group in groups.values()]}


def load_capture(path):
    with path.open("rb") as stream:
        raw = stream.read(MAX_BYTES + 1)
    if len(raw) > MAX_BYTES:
        raise ValueError("Capture exceeds the 2 MiB input limit.")
    def unique_object(pairs):
        result = {}
        for key, value in pairs:
            if key in result:
                raise ValueError("Duplicate JSON member.")
            result[key] = value
        return result

    def reject_constant(_value):
        raise ValueError("Non-finite JSON number.")

    return json.loads(raw, object_pairs_hook=unique_object, parse_constant=reject_constant)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("capture", type=Path)
    parser.add_argument("--graph-version", required=True)
    parser.add_argument("--webhook-version", required=True)
    parser.add_argument("--source", required=True, choices=["native", "reference", "synthetic"])
    args = parser.parse_args()
    try:
        report = inspect(load_capture(args.capture), args.graph_version, args.webhook_version, args.source)
    except (OSError, ValueError, RecursionError) as error:
        # JSON/parser errors may quote private input or paths. Keep CLI failures opaque.
        print(f"Capture rejected ({type(error).__name__}); check its envelope and input limits.", file=sys.stderr)
        return 1
    print(json.dumps(report, indent=2))
    return 0


if __name__ == "__main__":
    sys.exit(main())
