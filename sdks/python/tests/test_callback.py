import hashlib
import hmac
import json
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import parse_qs, urlsplit


def test_bot_receives_signed_callback_and_replies(palomar, palomar_app_secret, palomar_token):
    from palomar_test import Client
    bot = Client(palomar.base_url, token=palomar_token)
    errors = []

    class Handler(BaseHTTPRequestHandler):
        def do_GET(self):
            self.send_response(200)
            self.end_headers()
            self.wfile.write(parse_qs(urlsplit(self.path).query)["hub.challenge"][0].encode())

        def do_POST(self):
            try:
                raw = self.rfile.read(int(self.headers["content-length"]))
                expected = "sha256=" + hmac.new(palomar_app_secret.encode(), raw, hashlib.sha256).hexdigest()
                assert hmac.compare_digest(self.headers["x-hub-signature-256"], expected)
                message = json.loads(raw)["entry"][0]["changes"][0]["value"].get("messages", [{}])[0]
                if message.get("text", {}).get("body") == "Signed customer request":
                    bot.request("POST", "/v26.0/1000000000000201/messages", {
                        "messaging_product": "whatsapp", "to": message["from"], "type": "text",
                        "text": {"body": "Signed bot reply"}})
                self.send_response(200)
                self.end_headers()
            except Exception as error:
                errors.append(type(error).__name__)
                self.send_response(500)
                self.end_headers()

        def log_message(self, *_):
            pass

    receiver = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    thread = threading.Thread(target=receiver.serve_forever, daemon=True)
    thread.start()
    try:
        palomar.request("PUT", "/_palomar/webhook", {
            "scope": "app", "callback_url": f"http://127.0.0.1:{receiver.server_port}/callback",
            "verify_token": "synthetic-only", "fields": ["messages"]})
        palomar.inbound("15551230001", {"text": {"body": "Signed customer request"}})
        reply = palomar.wait_for_message(lambda m: m["direction"] == "outbound" and m["body"] == "Signed bot reply")
        palomar.wait_for_status(reply["id"], "delivered")
        palomar.wait_for_webhook(lambda c: c["status"] == "delivered" and
            json.loads(c["body"])["entry"][0]["changes"][0]["value"].get("messages", [{}])[0].get("text", {}).get("body") == "Signed customer request")
        assert errors == []
    finally:
        receiver.shutdown()
        receiver.server_close()
        thread.join(timeout=1)
