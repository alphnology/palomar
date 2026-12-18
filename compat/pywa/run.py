"""Execute the pinned SDK against a real Palomar process, saving success AND failure evidence."""

from contextlib import ExitStack
import argparse
import base64
import hashlib
import hmac
from datetime import datetime, timezone
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from importlib.metadata import version
import json
import logging
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import threading
from urllib.parse import parse_qs, urlsplit

from palomar import (PHONE, ROOT, SECRET, TOKEN, WABA, Palomar, expected_user_id, target,
                     until)

USER = "15551230001"
APP = "1000000000000001"
BUSINESS = "1000000000000000"
VERIFY_TOKEN = "pywa-verify"
BODY_LIMIT = 1024 * 1024


def journal(palomar, message_id):
    """Status transitions in Palomar's capture order. Each webhook is delivered by its own
    task, so with zero delays Pywa may receive two of them in either order."""
    order = []
    for capture in palomar.control("GET", "/_palomar/webhooks")["data"]:
        for change in json.loads(capture["body"])["entry"][0]["changes"]:
            order += [status["status"] for status in change["value"].get("statuses", [])
                      if status["id"] == message_id]
    return order


def check(condition, message):
    if not condition:
        raise AssertionError(message)


class Errors(logging.Handler):
    """Pywa logs, rather than raises, updates it fails to parse; treat those as failures."""

    def __init__(self):
        super().__init__(logging.ERROR)
        self.records = []

    def emit(self, record):
        self.records.append(record.getMessage())


def receiver(sdk, paths):
    """A loopback webhook endpoint whose challenge, signature and parsing are Pywa's own."""

    class Handler(BaseHTTPRequestHandler):
        def do_GET(self):
            query = parse_qs(urlsplit(self.path).query)
            body, status = sdk.webhook_challenge_handler(
                vt=query.get("hub.verify_token", [None])[0],
                ch=query.get("hub.challenge", [None])[0])
            self.reply(status, body)

        def do_POST(self):
            length = int(self.headers.get("Content-Length", 0))
            if length > BODY_LIMIT:
                return self.reply(413, "Too large")
            body = self.rfile.read(length)
            paths.append(urlsplit(self.path).path)
            text, status = (sdk.webhook_update_validator(body, self.headers.get("X-Hub-Signature-256"))
                            or sdk.webhook_update_handler(body))
            self.reply(status, text)

        def reply(self, status, text):
            data = str(text or "").encode()
            self.send_response(status)
            self.send_header("Content-Length", str(len(data)))
            self.end_headers()
            self.wfile.write(data)

        def log_message(self, *_):
            pass

    server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    return server


def exercise(palomar, stack, report):
    # Imports deliberately live inside the report boundary: missing SDKs fail visibly.
    import httpx
    from pywa import WhatsApp, handlers, types
    from pywa.errors import WhatsAppError

    report["versions"] = {name: version(name) for name in ("pywa", "httpx")}
    check(report["versions"] == {"pywa": "4.5.0", "httpx": "0.28.1"},
          "Install the pinned compat/pywa/requirements.txt")
    errors = Errors()
    logging.getLogger("pywa").addHandler(errors)
    stack.callback(logging.getLogger("pywa").removeHandler, errors)

    class LoopbackTransport(httpx.HTTPTransport):
        """Real TCP to Palomar; only the origin Pywa hard-codes is replaced."""

        def handle_request(self, request):
            request.url = httpx.URL(palomar.base + target(request.url, palomar.port))
            request.headers["host"] = f"127.0.0.1:{palomar.port}"
            report["request_count"] += 1
            return super().handle_request(request)

    def client(token=TOKEN, **webhook):
        session = stack.enter_context(httpx.Client(transport=LoopbackTransport(),
            trust_env=False, follow_redirects=False, timeout=5))
        return WhatsApp(phone_id=PHONE, token=token, waba_id=WABA, session=session,
                        api_version="26.0", **webhook)

    def expect_error(action, code, status):
        try:
            action()
        except WhatsAppError as error:
            check(error.code == code, f"Expected Graph error {code}; got {error.code}")
            check(error.status_code == status, "SDK lost the HTTP error status")
        else:
            raise AssertionError(f"Expected SDK error {code}")

    sdk = client(verify_token=VERIFY_TOKEN, app_secret=SECRET, validate_updates=True,
                 app_id=int(APP))
    statuses, inbound, taps, completions = [], [], [], []
    sdk.add_handlers(
        handlers.MessageStatusHandler(lambda _, status: statuses.append(
            (status.id, status.status.value))),
        handlers.MessageHandler(lambda _, message: inbound.append(message)),
        handlers.FlowCompletionHandler(lambda _, completion: completions.append(completion)),
        handlers.CallbackButtonHandler(lambda _, button: taps.append(button)))
    paths = []
    endpoint = receiver(sdk, paths)
    stack.callback(endpoint.server_close)
    stack.callback(endpoint.shutdown)
    origin = f"http://127.0.0.1:{endpoint.server_address[1]}"

    # As on Meta, a WABA override only receives fields the app subscribed to.
    check(bool(sdk.set_app_callback_url(app_id=int(APP), app_access_token=TOKEN,
                                        callback_url=origin + "/app", verify_token=VERIFY_TOKEN,
                                        fields=["messages"])),
          "SDK app callback registration was not accepted")
    check(bool(sdk.override_waba_callback_url(callback_url=origin + "/waba",
                                              verify_token=VERIFY_TOKEN)),
          "SDK WABA callback override was not accepted")
    report["passed"].append("SDK app subscription and WABA override, both answered by Pywa's "
                            "challenge handler")

    sent = sdk.send_message(to=USER, text="Hello from Pywa — café")
    check(sent.id.startswith("wamid."), "SDK did not parse the sent message ID")
    until(lambda: statuses, lambda value: {(sent.id, "sent"), (sent.id, "delivered")} <= set(value))
    check(journal(palomar, sent.id) == ["sent", "delivered"],
          f"Unexpected status order {journal(palomar, sent.id)}")
    check(set(paths) == {"/waba"}, f"Message webhooks bypassed the WABA override: {paths}")
    location = sdk.send_location(to=USER, latitude=18.4861, longitude=-69.9312,
                                 name="Santo Domingo")
    check(location.id != sent.id, "Message IDs must be distinct")
    messages = palomar.control("GET", "/_palomar/conversations")["data"]
    check(any(item["body"] == "Hello from Pywa — café" for item in messages),
          "The SDK's UTF-8 text was not stored")
    check(any(item.get("rich", {}).get("data", {}).get("latitude") == 18.4861
              for item in messages), "SDK location coordinates were not stored")
    report["passed"].append("typed text/location responses, stored content, signed status "
                            "webhooks parsed by Pywa in order")

    palomar.control("POST", f"/_palomar/sessions/{USER}/messages",
                    {"text": {"body": "Hola desde el simulador 🕊️"}})
    message = until(lambda: inbound, bool)[0]
    check(message.type == types.MessageType.TEXT, "Pywa did not type the inbound message")
    check(message.text == "Hola desde el simulador 🕊️", "Inbound text changed in transit")
    check(message.from_user.wa_id == USER, "Inbound sender was not parsed")
    bsuid = message.from_user.bsuid
    check(bsuid == expected_user_id(BUSINESS, USER), f"Pywa parsed an unexpected BSUID: {bsuid!r}")
    check(bool(sdk.indicate_typing(message_id=message.id)), "SDK typing request was rejected")
    activity = palomar.control("GET", "/_palomar/state")["data"]
    check(any(entry["phone_number_id"] == PHONE and entry["wa_id"] == USER
              for entry in activity.get("typing", [])), "SDK typing did not reach the simulator")
    report["passed"].append("SDK typing indicator and inbound read receipt")
    # Pywa's default identifier priority replies by BSUID through `recipient`.
    reply = message.reply_text("Recibido")
    check(reply.id.startswith("wamid."), "SDK reply was not accepted")
    until(lambda: statuses, lambda value: (reply.id, "delivered") in value)
    stored = palomar.control("GET", "/_palomar/conversations")["data"]
    check(any(item["id"] == reply.id and item["wa_id"] == USER and item.get("to_user_id")
              for item in stored), "The BSUID reply did not reach the simulated user")
    report["passed"].append("inbound text webhook parsed by Pywa with its BSUID; reply_text "
                            "sent by BSUID and delivered")

    check(not palomar.control("GET", "/_palomar/state")["data"].get("typing"), "Delivered reply did not stop typing")
    palomar.control("PUT", "/_palomar/settings", {"auto_read": True, "auto_read_delay_ms": 10})
    automatic = sdk.send_message(to=USER, text="Read automatically")
    until(lambda: statuses, lambda value: {(automatic.id, state) for state in
                                           ("sent", "delivered", "read")} <= set(value))
    check(journal(palomar, automatic.id) == ["sent", "delivered", "read"],
          "SDK automatic read status order changed")
    palomar.control("PUT", "/_palomar/settings", {"auto_read": False})
    report["passed"].append("automatic read status webhook parsed by Pywa")

    # A real PNG, encoded as multipart by HTTPX through the SDK upload method.
    image = base64.b64decode(
        "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+a3ioAAAAASUVORK5CYII=")
    uploaded = sdk.upload_media(media=image, mime_type="image/png", filename="pixel.png")
    metadata = sdk.get_media_url(media_id=uploaded.id)
    check(metadata.file_size == len(image), "SDK media metadata has the wrong size")
    check(sdk.get_media_bytes(url=metadata.url) == image, "SDK download bytes differ")
    picture = sdk.send_image(to=USER, image=uploaded, caption="Pywa upload")
    check(picture.id.startswith("wamid."), "SDK did not parse image send response")
    check(bool(sdk.delete_media(media_id=uploaded.id)), "SDK media deletion failed")
    report["passed"].append("SDK multipart upload, metadata, signed download, image send/delete")

    templates(palomar, sdk, image, statuses, taps, report)
    interactive(palomar, sdk, image, statuses, inbound, report)
    flows(palomar, sdk, statuses, completions, expect_error, report)
    encrypted_flows(palomar, sdk, statuses, completions, report)

    invalid = client(token="invalid-compatibility-token")
    expect_error(lambda: invalid.send_message(to=USER, text="Rejected"), 190, 401)
    credential = palomar.control("POST", "/_palomar/credentials", {
        "name": "Pywa reader", "waba_id": WABA, "access": "read_only"})
    reader = client(token=credential["access_token"])
    expect_error(lambda: reader.send_message(to=USER, text="Rejected"), 200, 403)
    palomar.control("DELETE", "/_palomar/credentials/" + credential["data"]["id"])
    expect_error(lambda: reader.send_message(to=USER, text="Revoked"), 190, 401)
    report["passed"].append("SDK authentication, read-only permissions and revocation errors")

    palomar.control("POST", "/_palomar/faults", {"code": 131047, "mode": "sync", "count": 1})
    expect_error(lambda: sdk.send_message(to=USER, text="Policy failure"), 131047, 400)
    report["passed"].append("SDK policy error parsing")
    check(not errors.records, f"Pywa logged errors: {errors.records}")


def templates(palomar, sdk, image, statuses, taps, report):
    """Pywa builds, uploads, reads and sends templates with Palomar's M4b components."""
    from pywa.types import templates as t

    def approve(created):
        palomar.control("POST", f"/_palomar/templates/{created.id}/review",
                        {"status": "APPROVED"})

    # Named variables, an image header whose example Pywa sends through Meta's resumable
    # upload steps, and quick replies.
    named = sdk.create_template(template=t.Template(
        name="pywa_named_promotion", category=t.TemplateCategory.MARKETING,
        language=t.TemplateLanguage.ENGLISH_US, parameter_format=t.ParamFormat.NAMED,
        components=[
            t.HeaderImage(example=image, mime_type="image/png"),
            t.BodyText(text="Hi {{first_name}}, your code is {{code}}.",
                       first_name="Ana", code="A1"),
            t.FooterText(text="Palomar"),
            t.Buttons(buttons=[t.QuickReplyButton(text="Stop promotions"),
                               t.QuickReplyButton(text="Keep me posted")]),
        ]))
    details = sdk.get_template(template_id=named.id)
    check(details.parameter_format == t.ParamFormat.NAMED, "Pywa read the wrong parameter format")
    handle = palomar.control("GET", "/_palomar/state")["data"].get("uploads", {})
    check(len(handle) == 1, "Pywa's header example did not use the resumable upload API")
    approve(named)
    media = sdk.upload_media(media=image, mime_type="image/png", filename="header.png")
    sent = sdk.send_template(
        to=USER, name="pywa_named_promotion", language=t.TemplateLanguage.ENGLISH_US,
        params=[t.HeaderImage.params(image=media.id),
                t.BodyText.params(first_name="Jessica", code="SKBUP2")])
    until(lambda: statuses, lambda value: (sent.id, "delivered") in value)
    stored = next(item for item in palomar.control("GET", "/_palomar/conversations")["data"]
                  if item["id"] == sent.id)
    check(stored["body"] == "Hi Jessica, your code is SKBUP2.", "Named values rendered wrongly")
    check(stored["template"]["header_attachment"]["media"]["id"] == media.id,
          "The uploaded header image was not attached")
    # The simulated user taps the label-only quick reply; Pywa parses Meta's button webhook.
    palomar.control("POST", f"/_palomar/sessions/{USER}/messages", {
        "type": "button", "context": {"message_id": sent.id},
        "button": {"payload": "Stop promotions", "text": "Stop promotions"}})
    tap = until(lambda: taps, bool)[0]
    check(tap.is_quick_reply and tap.data == "Stop promotions", "Pywa misread the quick reply")
    check(tap.reply_to_message.message_id == sent.id, "The tap lost its template context")
    report["passed"].append("SDK named template with uploaded image header, quick-reply tap "
                            "parsed by Pywa")

    # Positional variables, a location header, currency and date-time values, and every
    # parameterised button: URL variable, copy code, and a quick reply with a payload.
    positional = sdk.create_template(template=t.Template(
        name="pywa_payment_due", category=t.TemplateCategory.UTILITY,
        language=t.TemplateLanguage.ENGLISH_US,
        components=[
            t.HeaderLocation(),
            t.BodyText("Pay {{1}} by {{2}}.", "$10.00", "June 1"),
            t.Buttons(buttons=[
                t.URLButton(text="Pay now", url="https://shop.test/pay/{{1}}",
                            example="https://shop.test/pay/A1"),
                t.CopyCodeButton(example="250FF"),
                t.QuickReplyButton(text="Remind me later"),
            ]),
        ]))
    approve(positional)
    due = sdk.send_template(
        to=USER, name="pywa_payment_due", language=t.TemplateLanguage.ENGLISH_US,
        params=[t.HeaderLocation.params(lat=37.44, lon=-122.16, name="Philz Coffee",
                                        address="101 Forest Ave"),
                t.BodyText.params(t.Currency(fallback_value="$100.99", code="USD",
                                             amount_1000=100990),
                                  t.DateTime(fallback_value="February 25, 1977")),
                t.URLButton.params(url_variable="Gon%C3%A7alves", index=0),
                t.CopyCodeButton.params(coupon_code="WINTER25", index=1),
                t.QuickReplyButton.params(callback_data="remind", index=2)])
    until(lambda: statuses, lambda value: (due.id, "delivered") in value)
    stored = next(item for item in palomar.control("GET", "/_palomar/conversations")["data"]
                  if item["id"] == due.id)
    check(stored["body"] == "Pay $100.99 by February 25, 1977.", "Currency or date-time misrendered")
    check(stored["template"]["header_attachment"]["location"]["name"] == "Philz Coffee",
          "The location header was not kept")
    check(stored["template"]["buttons"] == [
        {"type": "url", "text": "Pay now", "url": "https://shop.test/pay/Gon%C3%A7alves"},
        {"type": "copy_code", "code": "WINTER25"},
        {"type": "quick_reply", "text": "Remind me later", "payload": "remind"}],
          f"Buttons rendered wrongly: {stored['template']['buttons']}")
    palomar.control("POST", f"/_palomar/sessions/{USER}/messages", {
        "type": "button", "context": {"message_id": due.id},
        "button": {"payload": "remind", "text": "Remind me later"}})
    until(lambda: taps, lambda value: any(tap.data == "remind" for tap in value))
    report["passed"].append("SDK positional template with location header, currency, "
                            "date-time, URL, copy-code and payload quick-reply buttons")


def interactive(palomar, sdk, image, statuses, inbound, report):
    """Pywa's CTA URL and location request messages, and a location sent in answer."""
    from pywa import types

    link = sdk.send_message(to=USER, text="Tap the button below to see available dates.",
                            footer="Dates subject to change.",
                            buttons=types.URLButton(title="See Dates",
                                                    url="https://shop.test/dates"))
    uploaded = sdk.upload_media(media=image, mime_type="image/png", filename="banner.png")
    banner = sdk.send_image(to=USER, image=uploaded, caption="New dates are out.",
                            buttons=types.URLButton(title="Book", url="https://shop.test/book"))
    stored = {item["id"]: item for item in palomar.control("GET", "/_palomar/conversations")["data"]}
    check(stored[link.id]["rich"]["data"]["action"]["parameters"]["url"] == "https://shop.test/dates",
          "The CTA URL was not kept")
    check(stored[banner.id]["rich"]["data"]["header"]["image"] == {"id": uploaded.id},
          "The CTA image header did not keep Pywa's uploaded media ID")
    request = sdk.request_location(to=USER, text="Share your pickup location.")
    until(lambda: statuses, lambda value: (request.id, "delivered") in value)
    seen = len(inbound)
    palomar.control("POST", f"/_palomar/sessions/{USER}/messages", {
        "type": "location", "context": {"message_id": request.id},
        "location": {"latitude": 40.78291, "longitude": -73.959075,
                     "name": "Solomon R. Guggenheim Museum"}})
    shared = until(lambda: inbound[seen:], bool)[0]
    check(shared.type == types.MessageType.LOCATION, "Pywa did not type the shared location")
    check(shared.location.latitude == 40.78291, "Shared coordinates changed in transit")
    check(shared.reply_to_message.message_id == request.id,
          "The shared location lost its request context")
    report["passed"].append("SDK CTA URL messages with text and uploaded image headers, and a "
                            "location request answered with a location parsed by Pywa")


def encrypted_flows(palomar, sdk, statuses, completions, report):
    """Real HTTP, Pywa key registration, and independent Node/OpenSSL endpoint crypto."""
    fixture = json.loads((ROOT / "tests/fixtures/flow-crypto.json").read_text())
    check(bool(sdk.set_business_public_key(public_key=fixture["public_key"])),
          "SDK Flow public key registration failed")
    requests = []

    class Endpoint(BaseHTTPRequestHandler):
        def log_message(self, *_):
            pass

        def do_POST(self):
            length = int(self.headers.get("Content-Length", "0"))
            if length > 32768:
                self.send_error(413)
                return
            body = self.rfile.read(length)
            expected = "sha256=" + hmac.new(SECRET.encode(), body, hashlib.sha256).hexdigest()
            if not hmac.compare_digest(self.headers.get("X-Hub-Signature-256", ""), expected):
                self.send_error(432)
                return
            result = subprocess.run(["node", "compat/pywa/flow-endpoint.mjs"], input=body,
                                    stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                                    cwd=ROOT, timeout=5, check=True)
            value = json.loads(result.stdout)
            requests.append(value["request"])
            encrypted = value["response"].encode()
            self.send_response(200)
            self.send_header("Content-Type", "text/plain")
            self.send_header("Content-Length", str(len(encrypted)))
            self.end_headers()
            self.wfile.write(encrypted)

    server = ThreadingHTTPServer(("127.0.0.1", 0), Endpoint)
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    try:
        flow = sdk.create_flow(name="SDK encrypted endpoint", categories=["SURVEY"],
                               endpoint_uri=f"http://127.0.0.1:{server.server_port}/flow")
        for request in [{"version": "3.0", "action": "ping"},
                        {"version": "3.0", "action": "INIT", "flow_token": "sdk-secret-token",
                         "data": {"name": "Ana"}}]:
            result = palomar.control("POST", f"/_palomar/flows/{flow.id}/exchange", {
                "phone_number_id": PHONE, "request": request})
            expected = {"data": {"status": "active"}} if request["action"] == "ping" else {
                "screen": "WELCOME", "data": {"name": "Ana"}}
            check(result == {"data": expected}, "Encrypted Flow response changed")
        check(len(requests) == 2 and requests[1]["flow_token"] == "sdk-secret-token",
              "Independent endpoint did not decrypt the request")
        check(bool(sdk.delete_flow(flow.id)), "SDK endpoint draft cleanup failed")
        from pywa import types
        definition = json.loads((ROOT / "tests/fixtures/endpoint-flow.json").read_text())
        dynamic = sdk.create_flow(name="SDK endpoint form", categories=["SURVEY"],
                                  endpoint_uri=f"http://127.0.0.1:{server.server_port}/flow",
                                  flow_json=definition, publish=True)
        sent = sdk.send_message(to=USER, text="Complete the endpoint form", buttons=types.FlowButton(
            title="Open form", flow_id=dynamic.id, flow_token="sdk-form-token",
            flow_action_type=types.FlowActionType.DATA_EXCHANGE))
        until(lambda: statuses, lambda values: (sent.id, "delivered") in values)
        seen = len(completions)
        path = f"/_palomar/flow-messages/{sent.id}"
        session = None
        def step(action, revision=None, form=None):
            nonlocal session
            body = {"phone_number_id": PHONE, "wa_id": USER, "action": action}
            if revision is not None:
                body["revision"] = revision
                body["session"] = session
            if form is not None:
                body["form"] = form
            result = palomar.control("POST", path, body)["data"]
            session = result.get("session", session)
            return result
        opened = step("open")
        check(opened["frame"]["screen"] == "DETAILS", "INIT did not select the first screen")
        confirmation = step("submit", opened["revision"], {"name": "Ana"})
        check(confirmation["frame"]["data"]["summary"] == "Hello Ana", "Endpoint data was lost")
        previous = step("back", confirmation["revision"])
        check(previous["frame"]["screen"] == "DETAILS", "Encrypted BACK failed")
        confirmation = step("submit", previous["revision"], {"name": "Ana"})
        check(bool(sdk.deprecate_flow(dynamic.id)), "Flow deprecation failed")
        check(step("submit", confirmation["revision"], {})["complete"], "Endpoint SUCCESS failed")
        completed = until(lambda: completions[seen:], bool)[0]
        check(completed.token == "sdk-form-token" and completed.response == {"name": "Ana"},
              "Pywa lost endpoint completion fields")
        check(completed.reply_to_message.id == sent.id, "Endpoint completion lost its invitation")
        check(step("open")["complete"], "Completed Flow did not remain completed")
        check(len(requests) == 7, "Reopening a completed Flow called its endpoint again")
        check(requests[4]["action"] == "BACK" and requests[4]["screen"] == "CONFIRM",
              "BACK did not name the screen being left")

    finally:
        server.shutdown()
        server.server_close()
        thread.join(timeout=5)
    report["passed"].append("SDK RSA public key setup and signed RSA-OAEP/AES-GCM ping/INIT "
                            "round trips, revisioned forms, BACK and typed completion through an independent Node/OpenSSL endpoint")


def flows(palomar, sdk, statuses, completions, expect_error, report):
    """Exercise Flow management, sending and completion using the pinned SDK."""
    from pywa import types
    flow_json = {
        "version": "7.3",
        "screens": [{"id": "WELCOME", "terminal": True, "layout": {
            "type": "SingleColumnLayout", "children": [
                {"type": "TextInput", "name": "name", "label": "Your name", "required": True},
                {"type": "Footer", "label": "Done", "on-click-action": {
                    "name": "complete", "payload": {"name": "${form.name}"}}}]}}]}
    flow = sdk.create_flow(name="SDK survey", categories=["SURVEY"])
    check(bool(sdk.update_flow_metadata(flow.id, name="SDK survey updated")),
          "SDK Flow metadata update failed")
    invalid = sdk.update_flow_json(flow.id, {"version": "7.3", "screens": []})
    # Meta reports the saved definition as success, with its validation errors beside it.
    check(bool(invalid) and bool(invalid.validation_errors), "SDK lost Flow JSON validation errors")
    expect_error(lambda: sdk.publish_flow(flow.id), 139002, 400)
    check(bool(sdk.update_flow_json(flow.id, flow_json)), "SDK Flow JSON upload failed")
    details = sdk.get_flow(flow.id)
    check(details.name == "SDK survey updated" and details.json_version == "7.3",
          "SDK Flow details changed")
    check(any(item.id == flow.id for item in sdk.get_flows()), "SDK Flow list lost the Flow")
    check(any(item.name == "flow.json" for item in sdk.get_flow_assets(flow.id)),
          "SDK Flow asset listing lost the definition")
    check(bool(sdk.publish_flow(flow.id)), "SDK Flow publish failed")
    check(str(sdk.get_flow(flow.id).status) == "PUBLISHED", "SDK Flow status changed")
    sent = sdk.send_message(to=USER, text="Complete this survey", buttons=types.FlowButton(
        title="Open survey", flow_id=flow.id, flow_token="sdk-flow-token",
        flow_action_type=types.FlowActionType.NAVIGATE, flow_action_screen="WELCOME"))
    until(lambda: statuses, lambda value: (sent.id, "delivered") in value)
    seen = len(completions)
    palomar.control("POST", f"/_palomar/sessions/{USER}/messages", {
        "type": "flow_completion", "context": {"message_id": sent.id},
        "flow_completion": {"steps": [{"screen": "WELCOME", "form": {"name": "Ana"}}]}})
    completed = until(lambda: completions[seen:], bool)[0]
    check(completed.token == "sdk-flow-token" and completed.response == {"name": "Ana"},
          "Pywa lost the Flow token or completion response")
    check(completed.reply_to_message.message_id == sent.id, "Flow completion lost context")
    choices = json.loads((ROOT / "tests/fixtures/choice-flow.json").read_text())
    choice_flow = sdk.create_flow(name="SDK rich choices", categories=["SURVEY"],
                                  flow_json=choices, publish=True)
    selected = {"delivery": "standard", "service": "express", "extras": ["standard"]}
    choice_sent = sdk.send_message(to=USER, text="Choose your service", buttons=types.FlowButton(
        title="Choose", flow_id=choice_flow.id, flow_token="sdk-choice-token",
        flow_action_type=types.FlowActionType.NAVIGATE, flow_action_screen="DETAILS",
        flow_action_payload={"options": choices["screens"][0]["data"]["options"]["__example__"]}))
    until(lambda: statuses, lambda value: (choice_sent.id, "delivered") in value)
    seen = len(completions)
    palomar.control("POST", f"/_palomar/sessions/{USER}/messages", {
        "type": "flow_completion", "context": {"message_id": choice_sent.id},
        "flow_completion": {"steps": [{"screen": "DETAILS", "form": selected}]}})
    choice_completed = until(lambda: completions[seen:], bool)[0]
    check(choice_completed.token == "sdk-choice-token" and choice_completed.response == selected,
          "SDK rich choice completion changed")
    expect_error(lambda: sdk.delete_flow(flow.id), 139004, 400)
    clone = sdk.create_flow(name="SDK clone", categories=["SURVEY"], clone_flow_id=flow.id)
    check(str(sdk.get_flow(clone.id).status) == "DRAFT", "SDK Flow clone is not a draft")
    check(bool(sdk.delete_flow(clone.id)), "SDK draft Flow deletion failed")
    check(bool(sdk.deprecate_flow(flow.id)), "SDK Flow deprecation failed")
    report["passed"].append("SDK Flow creation, metadata, multipart JSON validation, details, "
                            "publish, clone, delete, deprecate, lifecycle errors and typed nfm_reply completion")


def save_report(path, report):
    path = Path(path)
    path.parent.mkdir(parents=True, exist_ok=True)
    temporary = None
    try:
        with tempfile.NamedTemporaryFile(mode="w", dir=path.parent, delete=False) as file:
            temporary = Path(file.name)
            json.dump(report, file, indent=2, ensure_ascii=False)
            file.write("\n")
        temporary.replace(path)
    finally:
        if temporary is not None:
            temporary.unlink(missing_ok=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--setup-failed", choices=("dependencies", "build", "harness"))
    options = parser.parse_args()
    report = dict(status="failed", mode="loopback-http",
                  started_at=datetime.now(timezone.utc).isoformat(), passed=[], request_count=0)
    try:
        if options.setup_failed:
            report["stage"] = options.setup_failed
            raise RuntimeError("Prerequisite failed; see the command output")
        if not os.environ.get("PALOMAR_BIN"):
            # Never test a stale binary when run.py is invoked directly.
            report["stage"] = "build"
            subprocess.run(["cargo", "build", "--locked", "--quiet"], cwd=ROOT, check=True)
            del report["stage"]
        with ExitStack() as stack:
            palomar = stack.enter_context(Palomar())
            exercise(palomar, stack, report)
        report["status"] = "passed"
    except Exception as error:
        # Do not dump SDK exception bodies or URLs, which could contain scoped tokens.
        report["error"] = type(error).__name__
        if isinstance(error, AssertionError):
            report["detail"] = str(error)  # Only harness-authored assertion messages.
        elif isinstance(error, ModuleNotFoundError):
            report["detail"] = ("Install compat/pywa/requirements.txt in the Python "
                                "environment running this command")
        print(f"Pywa compatibility failed ({type(error).__name__}); "
              "check dependencies and the last completed case in the report.", file=sys.stderr)
    report["finished_at"] = datetime.now(timezone.utc).isoformat()
    path = os.environ.get("PALOMAR_PYWA_REPORT", ROOT / "local/tmp/reports/pywa-compatibility-result.json")
    save_report(path, report)
    print(json.dumps(report, indent=2, ensure_ascii=False))
    return 0 if report["status"] == "passed" else 1


if __name__ == "__main__":
    sys.exit(main())
