"""Bounded, socket-free access to the real Rust router; standard library only."""

import json
from pathlib import Path
import subprocess
import tempfile
import threading
from urllib.parse import urlsplit

ROOT = Path(__file__).resolve().parents[2]
TOKEN = "palomar-compatibility-only"
PHONE = "1000000000000201"
WABA = "1000000000000101"
FRAME_LIMIT = 2 * 1024 * 1024
BODY_LIMIT = 256 * 1024


def route(url):
    """Accept only the SDK's Graph authority or the bridge's signed media URLs."""
    parsed = urlsplit(str(url))
    if parsed.username is not None or parsed.password is not None or parsed.fragment:
        raise ValueError("Credentials and fragments are forbidden in compatibility URLs")
    graph = (parsed.scheme == "https" and parsed.netloc == "graph.facebook.com"
             and parsed.path.startswith("/v26.0/"))
    media = (parsed.scheme == "http" and parsed.netloc in ("localhost:4590", "127.0.0.1:4590")
             and parsed.path.startswith("/_media/"))
    if not (graph or media):
        raise ValueError("Compatibility transport rejected an unexpected destination")
    return parsed.path + ("?" + parsed.query if parsed.query else "")


class Bridge:
    """One fresh emulator per context, never an existing user instance."""

    def __init__(self, executable=None, timeout=15):
        self.executable = Path(executable or ROOT / "target/debug/examples/compat_bridge")
        self.timeout = timeout
        self.process = None
        self.log = None

    def __enter__(self):
        self.log = tempfile.TemporaryFile()
        try:
            self.process = subprocess.Popen(
                [str(self.executable.resolve())], cwd=ROOT,
                stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=self.log,
            )
        except BaseException:
            self.log.close()
            raise
        return self

    def request(self, method, uri, headers=(), body=b""):
        if len(body) > BODY_LIMIT:
            raise ValueError("Compatibility request body exceeds 256 KiB")
        frame = json.dumps(dict(method=method, uri=uri, headers=list(headers), body=list(body)),
                           separators=(",", ":")).encode() + b"\n"
        if len(frame) > FRAME_LIMIT:
            raise ValueError("Compatibility request frame exceeds 2 MiB")
        result = []

        def exchange():
            try:
                self.process.stdin.write(frame)
                self.process.stdin.flush()
                result.append(self.process.stdout.readline(FRAME_LIMIT + 1))
            except BaseException as error:
                result.append(error)

        worker = threading.Thread(target=exchange, daemon=True)
        worker.start()
        worker.join(self.timeout)
        if worker.is_alive():
            self.process.kill()
            self.process.wait(timeout=5)
            worker.join(5)
            raise TimeoutError("Compatibility bridge request timed out")
        if isinstance(result[0], BaseException):
            raise RuntimeError("Compatibility bridge I/O failed") from result[0]
        response = result[0]
        if not response.endswith(b"\n") or len(response) > FRAME_LIMIT:
            raise RuntimeError("Compatibility bridge returned an incomplete or oversized frame")
        return json.loads(response)

    def control(self, method, uri, value=None):
        response = self.request(method, uri, [("host", "localhost:4590"),
            ("authorization", "Bearer " + TOKEN), ("content-type", "application/json")],
            b"" if value is None else json.dumps(value).encode())
        if response["status"] != 200:
            raise RuntimeError(f"Control request failed with status {response['status']}")
        return json.loads(bytes(response["body"]))

    def __exit__(self, error_type, _error, _traceback):
        try:
            self.process.stdin.close()
            try:
                code = self.process.wait(timeout=5)
            except subprocess.TimeoutExpired:
                self.process.kill()
                self.process.wait(timeout=5)
                raise RuntimeError("Compatibility bridge failed to shut down") from None
            if code != 0 and error_type is None:
                raise RuntimeError(f"Compatibility bridge exited with status {code}")
        finally:
            self.process.stdout.close()
            self.log.close()
