"""Synchronous local test controls; no proxy, redirect or real-profile discovery."""
from __future__ import annotations

import http.client
import json
import math
import os
from pathlib import Path
import re
import signal
import socket
import subprocess
import threading
import time
from typing import Any, Callable, TypedDict
from urllib.parse import quote, unquote, urlsplit
from uuid import uuid4


class Message(TypedDict):
    id: str
    status: str
    direction: str
    body: str
    wa_id: str
    phone_number_id: str
    waba_id: str


class Capture(TypedDict):
    id: str
    status: str
    body: str
    waba_id: str


class ControlError(Exception):
    """Sanitized transport/protocol outcome; response bodies are never attached."""

    def __init__(self, message: str, status: int | None = None):
        super().__init__(message)
        self.status = status


def _duration(value: float, maximum: float) -> float:
    if not math.isfinite(value) or not 0 < value <= maximum:
        raise ControlError("Invalid timeout or polling interval")
    return value


def _origin(value: str) -> tuple[str, str, int]:
    try:
        url = urlsplit(value)
        if (url.scheme != "http" or url.hostname not in ("127.0.0.1", "::1")
                or url.username is not None or url.password is not None
                or url.query or url.fragment or url.path not in ("", "/")):
            raise ValueError()
        port = 80 if url.port is None else url.port
        if port == 0:
            raise ValueError()
        return f"http://{url.netloc}", url.hostname, port
    except ValueError:
        raise ControlError("A literal loopback HTTP origin is required") from None


def _records(value: Any, required: tuple[str, ...]) -> list[Any]:
    if (not isinstance(value, dict) or not isinstance(value.get("data"), list)
            or not all(isinstance(row, dict) and all(isinstance(row.get(k), str) for k in required)
                       for row in value["data"])):
        raise ControlError("Unexpected control response shape")
    return value["data"]


class Client:
    """Attach only; callers explicitly choose reset, and never acquire process ownership."""

    def __init__(self, base_url: str, *, token: str = "EMULATOR_TOKEN", timeout: float = 3):
        self.base_url, self._host, self._port = _origin(base_url)
        self._token, self._timeout = token, _duration(timeout, 30)
        self._messages: set[str] = set()
        self._captures: set[str] = set()
        self._consumption_lock = threading.Lock()

    def __repr__(self) -> str:
        return f"Client({self.base_url!r})"

    def request(self, method: str, path: str, body: Any = None, *, timeout: float | None = None) -> Any:
        if (not re.match(r"^/(?:_palomar(?:/|$)|v\d+\.\d+/|health$)", path)
                or "\\" in path or urlsplit(path).fragment
                or any(p in (".", "..") for p in unquote(urlsplit(path).path).split("/"))):
            raise ControlError("Only explicit local control or versioned Graph paths are allowed")
        limit = _duration(self._timeout if timeout is None else timeout, 30)
        try:
            payload = None if body is None else json.dumps(body, ensure_ascii=False, allow_nan=False).encode()
        except (TypeError, ValueError):
            raise ControlError("Control payload must be JSON serializable") from None
        if payload is not None and len(payload) > 1024 * 1024:
            raise ControlError("Control payload exceeds 1 MiB")
        connection = http.client.HTTPConnection(self._host, self._port, timeout=limit)
        expired = threading.Event()
        active_socket: list[socket.socket] = []

        def interrupt() -> None:
            expired.set()
            if active_socket:
                try:
                    active_socket[0].shutdown(socket.SHUT_RDWR)
                except OSError:
                    pass

        timer = threading.Timer(limit, interrupt)
        timer.daemon = True
        timer.start()
        try:
            connection.connect()
            if connection.sock is not None:
                active_socket.append(connection.sock)
            if expired.is_set():
                raise ControlError("Control request deadline exceeded")
            connection.request(method, path, payload,
                               {"authorization": "Bearer " + self._token, "content-type": "application/json"})
            response = connection.getresponse()
            if not 200 <= response.status < 300:
                raise ControlError(f"Control request failed (HTTP {response.status})", response.status)
            raw = response.read(64 * 1024 * 1024 + 1)
            if expired.is_set():
                raise ControlError("Control request deadline exceeded")
            if len(raw) > 64 * 1024 * 1024:
                raise ControlError("Control response exceeds 64 MiB")
            try:
                return json.loads(raw)
            except (ValueError, UnicodeError):
                raise ControlError("Control response is not JSON") from None
        except ControlError:
            raise
        except (OSError, http.client.HTTPException, ValueError) as error:
            raise ControlError("Control request deadline exceeded" if expired.is_set() or isinstance(error, TimeoutError)
                               else "Control request failed") from None
        finally:
            timer.cancel()
            connection.close()

    def reset(self) -> None:
        self.request("POST", "/_palomar/reset")
        with self._consumption_lock:
            self._messages.clear()
            self._captures.clear()

    def inbound(self, wa_id: str, body: dict[str, Any]) -> Any:
        return self.request("POST", f"/_palomar/sessions/{quote(wa_id, safe='')}/messages", body)

    def read(self, wa_id: str, body: dict[str, Any] | None = None) -> Any:
        return self.request("POST", f"/_palomar/sessions/{quote(wa_id, safe='')}/read", body or {})

    def play(self, wa_id: str, body: dict[str, Any]) -> Any:
        return self.request("POST", f"/_palomar/sessions/{quote(wa_id, safe='')}/play", body)

    def flow_action(self, message_id: str, body: dict[str, Any]) -> Any:
        return self.request("POST", f"/_palomar/flow-messages/{quote(message_id, safe='')}", body)

    def diagnostics(self) -> Any:
        return self.request("GET", "/_palomar/diagnostics")

    def messages(self, *, timeout: float | None = None) -> list[Message]:
        return _records(self.request("GET", "/_palomar/conversations", timeout=timeout),
                        ("id", "status", "direction", "body", "wa_id", "phone_number_id", "waba_id"))

    def captures(self, *, timeout: float | None = None) -> list[Capture]:
        return _records(self.request("GET", "/_palomar/webhooks", timeout=timeout), ("id", "status", "body", "waba_id"))

    def wait_for_message(self, predicate: Callable[[Message], bool], *, timeout: float = 5,
                         poll: float = .025, cancel: threading.Event | None = None) -> Message:
        return self._wait(self.messages, predicate, timeout, poll, cancel, self._messages)

    def wait_for_webhook(self, predicate: Callable[[Capture], bool], *, timeout: float = 5,
                         poll: float = .025, cancel: threading.Event | None = None) -> Capture:
        return self._wait(self.captures, predicate, timeout, poll, cancel, self._captures)

    def wait_for_status(self, message_id: str, status: str, *, timeout: float = 5,
                        poll: float = .025, cancel: threading.Event | None = None) -> Message:
        return self._wait(self.messages, lambda m: m["id"] == message_id and m["status"] == status,
                          timeout, poll, cancel, None)

    def _wait(self, load: Callable[..., list[Any]], predicate: Callable[[Any], bool], timeout: float,
              poll: float, cancel: threading.Event | None, consumed: set[str] | None) -> Any:
        end = time.monotonic() + _duration(timeout, 300)
        _duration(poll, 1)
        count = 0
        while time.monotonic() < end:
            if cancel is not None and cancel.is_set():
                raise ControlError("Expectation cancelled")
            remaining = end - time.monotonic()
            if remaining <= 0:
                break
            values = load(timeout=min(self._timeout, remaining))
            count = len(values)
            with self._consumption_lock:
                if consumed is not None:
                    consumed.intersection_update(row["id"] for row in values)
            for value in values:
                if predicate(value):
                    with self._consumption_lock:
                        if consumed is not None and value["id"] in consumed:
                            continue
                        if consumed is not None:
                            consumed.add(value["id"])
                        return value
            (cancel or threading.Event()).wait(max(0, min(poll, end - time.monotonic())))
        raise ControlError(f"Expectation deadline exceeded ({count} retained observations; history may be evicted or reset)")


class Server:
    """A dedicated subprocess with fresh settings and bounded, idempotent cleanup."""

    def __init__(self, binary: str | Path, *, startup_timeout: float = 10,
                 token: str | None = None, app_secret: str | None = None,
                 manual_time: bool = False, time_origin_seconds: int | None = None):
        if time_origin_seconds is not None and (not manual_time or type(time_origin_seconds) is not int
                                                or not 0 <= time_origin_seconds <= 253402300799):
            raise ControlError("A valid time origin requires manual time")
        self._time_args = ["--manual-time"] if manual_time else []
        if time_origin_seconds is not None:
            self._time_args += ["--manual-time-start", str(time_origin_seconds)]
        self._binary = str(Path(binary).resolve())
        self._startup_timeout = _duration(startup_timeout, 30)
        self._token, self._app_secret = token, app_secret
        self._process: subprocess.Popen[bytes] | None = None
        self._reader: threading.Thread | None = None
        self.client: Client

    @property
    def pid(self) -> int | None:
        return self._process.pid if self._process is not None else None

    def start(self) -> Server:
        if self._process is not None:
            raise ControlError("This server already owns a process")
        token = self._token if self._token is not None else str(uuid4())
        environment = {key: os.environ[key] for key in ("PATH", "SystemRoot", "WINDIR", "TMPDIR", "TEMP", "TMP") if key in os.environ}
        environment.update(RUST_LOG="info", NO_COLOR="1", PALOMAR_TOKEN=token,
                           PALOMAR_APP_SECRET=self._app_secret if self._app_secret is not None else str(uuid4()))
        try:
            self._process = subprocess.Popen([self._binary, "--host", "127.0.0.1", "--port", "0", "--auth-mode", "strict", *self._time_args],
                                             env=environment, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
        except OSError:
            raise ControlError("Owned Palomar process could not start") from None
        process = self._process
        ports: list[int] = []

        def drain() -> None:
            assert process.stderr is not None
            # Bounded reads tolerate a child emitting arbitrary partial log lines.
            tail = b""
            while chunk := process.stderr.read1(4096):
                tail = (tail + chunk)[-8192:]
                found = re.search(rb"address=127\.0\.0\.1:(\d+)\s", tail)
                if found and not ports:
                    ports.append(int(found[1]))

        self._reader = threading.Thread(target=drain, daemon=True)
        self._reader.start()
        deadline = time.monotonic() + self._startup_timeout
        try:
            while time.monotonic() < deadline and process.poll() is None:
                if ports:
                    client = Client(f"http://127.0.0.1:{ports[0]}", token=token)
                    try:
                        health = client.request("GET", "/health", timeout=min(.5, max(.001, deadline - time.monotonic())))
                        if isinstance(health, dict) and health.get("status") == "ok" and health.get("service") == "palomar":
                            self.client = client
                            return self
                    except ControlError:
                        pass
                time.sleep(.01)
            raise ControlError("Owned Palomar process did not become ready before its startup deadline")
        except BaseException:
            self.stop()
            raise

    def stop(self) -> None:
        process = self._process
        if process is None:
            return
        try:
            if process.poll() is None:
                process.send_signal(signal.SIGINT)
                try:
                    process.wait(timeout=3)
                except subprocess.TimeoutExpired:
                    process.kill()
                    try:
                        process.wait(timeout=3)
                    except subprocess.TimeoutExpired:
                        raise ControlError("Owned Palomar process did not stop") from None
        finally:
            if process.poll() is not None:
                if self._reader is not None:
                    self._reader.join(timeout=1)
                if process.stderr is not None:
                    process.stderr.close()
                self._process = None

    def __enter__(self) -> Server:
        return self.start()

    def __exit__(self, *_: object) -> None:
        self.stop()
