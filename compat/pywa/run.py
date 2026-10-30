"""Execute the pinned SDK against Palomar, saving success AND failure evidence."""

from contextlib import ExitStack
import argparse
from datetime import datetime, timezone
from hashlib import sha256
from importlib.metadata import version
import json
import os
from pathlib import Path
import sys
import tempfile

from bridge import Bridge, PHONE, ROOT, TOKEN, WABA, route

USER = "15551230001"


def check(condition, message):
    if not condition:
        raise AssertionError(message)


def exercise(bridge, report):
    # Imports deliberately live inside the report boundary: missing SDKs fail visibly.
    import httpx
    from pywa import WhatsApp
    from pywa.errors import WhatsAppError

    report["versions"] = {name: version(name) for name in ("pywa", "httpx")}
    check(report["versions"] == {"pywa": "4.5.0", "httpx": "0.28.1"},
          "Install the pinned compat/pywa/requirements.txt")

    class RouterTransport(httpx.BaseTransport):
        def handle_request(self, request):
            uri = route(request.url)
            headers = [(key, value) for key, value in request.headers.multi_items()
                       if key.lower() != "host"]
            headers.append(("host", "localhost:4590"))
            response = bridge.request(request.method, uri, headers, request.read())
            report["request_count"] += 1
            return httpx.Response(response["status"], headers=response["headers"],
                                  content=bytes(response["body"]), request=request)

    with ExitStack() as stack:
        def client(token=TOKEN, phone=PHONE):
            session = stack.enter_context(httpx.Client(transport=RouterTransport(),
                trust_env=False, follow_redirects=False))
            return WhatsApp(phone_id=phone, token=token, waba_id=WABA,
                            session=session, api_version="26.0")

        def expect_error(action, code, status):
            try:
                action()
            except WhatsAppError as error:
                check(error.code == code, f"Expected Graph error {code}; got {error.code}")
                check(error.status_code == status, "SDK lost the HTTP error status")
            else:
                raise AssertionError(f"Expected SDK error {code}")

        sdk = client()
        sent = sdk.send_message(to=USER, text="Hello from Pywa — café")
        check(sent.id.startswith("wamid."), "SDK did not parse the sent message ID")
        location = sdk.send_location(to=USER, latitude=18.4861, longitude=-69.9312,
                                     name="Santo Domingo")
        check(location.id != sent.id, "Message IDs must be distinct")
        messages = bridge.control("GET", "/_palomar/conversations")["data"]
        check(any(item["body"] == "Hello from Pywa — café" for item in messages),
              "The SDK's UTF-8 text was not stored")
        check(any(item.get("rich", {}).get("data", {}).get("latitude") == 18.4861
                  for item in messages), "SDK location coordinates were not stored")
        report["passed"].append("typed text/location responses and stored content")

        # A real PNG, encoded as multipart by HTTPX through the SDK upload method.
        import base64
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

        invalid = client(token="invalid-compatibility-token")
        expect_error(lambda: invalid.send_message(to=USER, text="Rejected"), 190, 401)
        credential = bridge.control("POST", "/_palomar/credentials", {
            "name": "Pywa reader", "waba_id": WABA, "access": "read_only"})
        reader = client(token=credential["access_token"])
        expect_error(lambda: reader.send_message(to=USER, text="Rejected"), 200, 403)
        bridge.control("DELETE", "/_palomar/credentials/" + credential["data"]["id"])
        expect_error(lambda: reader.send_message(to=USER, text="Revoked"), 190, 401)
        report["passed"].append("SDK authentication, read-only permissions and revocation errors")

        bridge.control("POST", "/_palomar/faults", {"code": 131047, "mode": "sync", "count": 1})
        expect_error(lambda: sdk.send_message(to=USER, text="Policy failure"), 131047, 400)
        report["passed"].append("SDK policy error parsing")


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
    report = dict(status="failed", mode="router-bridge", started_at=datetime.now(timezone.utc).isoformat(),
                  passed=[], request_count=0)
    try:
        if options.setup_failed:
            report["stage"] = options.setup_failed
            raise RuntimeError("Prerequisite failed; see the command output")
        executable = ROOT / "target/debug/examples/compat_bridge"
        report["bridge_sha256"] = sha256(executable.read_bytes()).hexdigest()
        with Bridge(executable) as bridge:
            exercise(bridge, report)
        report["status"] = "passed"
    except Exception as error:
        # Do not dump SDK exception bodies or URLs, which could contain scoped tokens.
        report["error"] = type(error).__name__
        if isinstance(error, AssertionError):
            report["detail"] = str(error)  # Only harness-authored assertion messages.
        elif isinstance(error, ModuleNotFoundError):
            report["detail"] = "Install compat/pywa/requirements.txt in the Python environment running this command"
        print(f"Pywa compatibility failed ({type(error).__name__}); "
              "check dependencies and the last completed case in the report.", file=sys.stderr)
    report["finished_at"] = datetime.now(timezone.utc).isoformat()
    path = os.environ.get("PALOMAR_PYWA_REPORT", ROOT / "local/pywa-compatibility-result.json")
    save_report(path, report)
    print(json.dumps(report, indent=2, ensure_ascii=False))
    return 0 if report["status"] == "passed" else 1


if __name__ == "__main__":
    sys.exit(main())
