"""Start a fresh Palomar process on loopback and route SDK URLs to it; standard library only."""

import json
import os
from pathlib import Path
import re
import subprocess
import threading
import time
from urllib.parse import urlsplit
import urllib.request

ROOT = Path(__file__).resolve().parents[2]
TOKEN = "palomar-compatibility-only"
SECRET = "palomar-compatibility-secret"
PHONE = "1000000000000201"
WABA = "1000000000000101"
STARTUP_TIMEOUT = 10
ADDRESS = re.compile(rb"address=127\.0\.0\.1:(\d+)\s")


def target(url, port):
    """Map the SDK's fixed Graph authority, or Palomar's own signed media URLs, to loopback.

    Pywa always sets ``https://graph.facebook.com/v{version}`` as its base URL, so only the
    origin is rewritten; path, query, headers and body reach Palomar unchanged over TCP.
    """
    parsed = urlsplit(str(url))
    if parsed.username is not None or parsed.password is not None or parsed.fragment:
        raise ValueError("Credentials and fragments are forbidden in compatibility URLs")
    graph = (parsed.scheme == "https" and parsed.netloc == "graph.facebook.com"
             and parsed.path.startswith("/v26.0/"))
    media = (parsed.scheme == "http" and parsed.netloc == f"127.0.0.1:{port}"
             and parsed.path.startswith("/_media/"))
    if not (graph or media):
        raise ValueError("Compatibility transport rejected an unexpected destination")
    if any(segment in (".", "..") for segment in parsed.path.split("/")):
        raise ValueError("Dot segments could escape the allowed path prefix")
    return parsed.path + ("?" + parsed.query if parsed.query else "")


class Palomar:
    """One fresh strict-mode emulator per context, never an existing user instance."""

    def __init__(self, executable=None, timeout=STARTUP_TIMEOUT):
        self.executable = Path(executable or os.environ.get("PALOMAR_BIN")
                               or ROOT / "target/debug/palomar")
        self.timeout = timeout
        self.process = None
        self.port = None
        self.stderr = bytearray()
        # Keep every harness request on loopback even in a shell with HTTP_PROXY set.
        self.http = urllib.request.build_opener(urllib.request.ProxyHandler({}))

    def __enter__(self):
        self.process = subprocess.Popen(
            [str(self.executable.resolve()), "--host", "127.0.0.1", "--port", "0",
             "--auth-mode", "strict", "--sent-delay-ms", "0", "--delivered-delay-ms", "0",
             "--no-auto-review-templates", "--webhook-retry-delay-ms", "10",
             # The harness's Flow endpoint is a loopback HTTP server.
             "--allow-http-flow-endpoints"],
            cwd=ROOT, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE,
            # Only these variables: never inherit a developer's PALOMAR_* configuration.
            env={"PATH": os.environ.get("PATH", ""), "PALOMAR_TOKEN": TOKEN,
                 "PALOMAR_APP_SECRET": SECRET, "RUST_LOG": "info", "NO_COLOR": "1"},
        )
        ready = threading.Event()

        def drain():
            for line in self.process.stderr:
                self.stderr = (self.stderr + line)[-65536:]
                if self.port is None and (match := ADDRESS.search(line)):
                    self.port = int(match.group(1))
                    ready.set()
            ready.set()

        threading.Thread(target=drain, daemon=True).start()
        if not ready.wait(self.timeout) or self.port is None:
            self.stop()
            raise TimeoutError("Palomar did not report a loopback address")
        return self

    @property
    def base(self):
        return f"http://127.0.0.1:{self.port}"

    def control(self, method, path, value=None):
        request = urllib.request.Request(
            self.base + path, method=method,
            data=None if value is None else json.dumps(value).encode(),
            headers={"Authorization": "Bearer " + TOKEN, "Content-Type": "application/json"})
        with self.http.open(request, timeout=5) as response:
            return json.loads(response.read())

    def stop(self):
        if self.process.poll() is None:
            self.process.terminate()
            try:
                self.process.wait(timeout=5)
            except subprocess.TimeoutExpired:
                self.process.kill()
                self.process.wait(timeout=5)
        self.process.stderr.close()

    def __exit__(self, *_):
        self.stop()


def expected_user_id(scope, wa_id):
    """Palomar's documented BSUID derivation (FNV-1a), reimplemented independently."""
    value = 0xcbf29ce484222325
    for byte in scope.encode() + b"\0" + wa_id.encode():
        value = ((value ^ byte) * 0x100000001b3) % 2**64
    return f"US.{value:020d}"


def until(read, predicate, timeout=5):
    """Poll observable state with a deadline instead of sleeping for a fixed time."""
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        value = read()
        if predicate(value):
            return value
        time.sleep(0.01)
    raise AssertionError("The expected observable state did not arrive within five seconds")
