#!/usr/bin/env python3
"""Manual loopback load diagnostic. No external packages or timing assertions."""

import argparse
import concurrent.futures
import hashlib
import http.client
import json
import os
from pathlib import Path
import platform
import signal
import socket
import subprocess
import tempfile
import threading
import time
from urllib.parse import urlsplit


HEADERS = {"authorization": "Bearer EMULATOR_TOKEN", "content-type": "application/json"}
MESSAGE_PATH = "/_palomar/sessions/15551230001/messages"
PHONE = "/v26.0/1000000000000201"


def request(port, method, path, body=None, content_type="application/json", conn=None):
    owned = conn is None
    conn = conn or http.client.HTTPConnection("127.0.0.1", port, timeout=20)
    try:
        conn.request(method, path, body, {**HEADERS, "content-type": content_type})
        response = conn.getresponse()
        data = response.read()
        if response.status != 200:
            raise RuntimeError(f"{method} {path}: {response.status} {data[:500]!r}")
        return data
    finally:
        if owned:
            conn.close()


def snapshot(port):
    return json.loads(request(port, "GET", "/_palomar/state"))["data"]


class Server:
    def __init__(self, binary, folder, persist):
        self.binary, self.folder, self.persist = binary, folder, persist
        self.path = folder / "state.json"
        self.proc = None
        self.log = None

    def start(self):
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", 0))
            self.port = sock.getsockname()[1]
        env = {k: v for k, v in os.environ.items() if not k.startswith("PALOMAR_")}
        env["RUST_LOG"] = "warn"
        args = [str(self.binary), "--host", "127.0.0.1", "--port", str(self.port)]
        if self.persist:
            args += ["--persist", str(self.path)]
        self.log = (self.folder / "server.log").open("ab")
        started = time.perf_counter()
        self.proc = subprocess.Popen(args, stdout=self.log, stderr=self.log, env=env)
        while time.perf_counter() - started < 30:
            if self.proc.poll() is not None:
                raise RuntimeError((self.folder / "server.log").read_text()[-3000:])
            try:
                request(self.port, "GET", "/_palomar/health")
                return (time.perf_counter() - started) * 1000
            except (OSError, http.client.HTTPException):
                time.sleep(0.01)
        raise RuntimeError("server readiness timed out")

    def stop(self, crash=False):
        if self.proc is None:
            return 0
        started = time.perf_counter()
        if self.proc.poll() is None:
            self.proc.send_signal(signal.SIGKILL if crash else signal.SIGINT)
        try:
            code = self.proc.wait(timeout=30)
        except subprocess.TimeoutExpired:
            self.proc.kill()
            self.proc.wait()
            raise
        finally:
            self.log.close()
            self.proc = None
        if not crash and code != 0:
            raise RuntimeError(f"server exit {code}")
        return (time.perf_counter() - started) * 1000


def text_body(worker, sequence, size, fill="x"):
    marker = f"load:{worker}:{sequence}:{time.monotonic_ns()}:"
    return json.dumps({"type": "text", "text": {"body": marker.ljust(size, fill)}},
                      ensure_ascii=False).encode()


def progress(data, clients):
    latest, newest = [0] * clients, 0
    for message in data["messages"]:
        fields = message.get("body", "").split(":", 4)
        if len(fields) == 5 and fields[0] == "load":
            worker, sequence, timestamp = map(int, fields[1:4])
            if 0 <= worker < clients:
                latest[worker] = max(latest[worker], sequence)
                newest = max(newest, timestamp)
    return latest, newest


def upload_media(server, mebibytes):
    expected = {}
    for index in range((mebibytes + 15) // 16):
        size = min(16, mebibytes - 16 * index) * 1024 * 1024
        data = bytes([65 + index]) * size
        body = (b'--load-media\r\nContent-Disposition: form-data; name="messaging_product"'
                b'\r\n\r\nwhatsapp\r\n--load-media\r\nContent-Disposition: form-data; '
                b'name="file"; filename="load.txt"\r\nContent-Type: text/plain\r\n\r\n'
                + data + b"\r\n--load-media--\r\n")
        result = json.loads(request(server.port, "POST", PHONE + "/media", body,
                                    "multipart/form-data; boundary=load-media"))
        expected[result["id"]] = hashlib.sha256(data).hexdigest()
    return expected


def percentiles(samples):
    samples.sort()
    return {f"p{p}_ms": samples[min(len(samples) - 1, len(samples) * p // 100)] / 1e6
            for p in (50, 95, 99)} | {"max_ms": samples[-1] / 1e6, "samples": len(samples)}


def run_case(binary, clients, size, seconds, persist, media_mib, crash, unicode_text=False):
    with tempfile.TemporaryDirectory(prefix="palomar-load-") as folder:
        server = Server(binary, Path(folder), persist)
        fill = "🕊" if unicode_text else "x"
        try:
            server.start()
            # Start each measured case at the retention cap, with warm request paths.
            conn = http.client.HTTPConnection("127.0.0.1", server.port, timeout=20)
            try:
                for index in range(1024):
                    request(server.port, "POST", MESSAGE_PATH, text_body(-1, index, size, fill), conn=conn)
            finally:
                conn.close()
            expected_media = upload_media(server, media_mib)
            counts, samples, failures = [0] * clients, [[] for _ in range(clients)], []
            barrier = threading.Barrier(clients + 1)
            done = threading.Event()
            observed = {"replacements_seen": 0, "manifest_bytes": 0,
                        "manifest_bytes_written_seen": 0, "max_checkpoint_age_ms": 0,
                        "max_requests_ahead": 0, "peak_rss_kib": 0, "parse_errors": []}
            started = time.perf_counter()

            def client(worker):
                connection = http.client.HTTPConnection("127.0.0.1", server.port, timeout=20)
                barrier.wait()
                try:
                    while time.perf_counter() < deadline:
                        body = text_body(worker, counts[worker] + 1, size, fill)
                        begin = time.perf_counter_ns()
                        request(server.port, "POST", MESSAGE_PATH, body, conn=connection)
                        elapsed = time.perf_counter_ns() - begin
                        counts[worker] += 1
                        # Bounded diagnostic memory: every 16th request, up to 1M per client.
                        if counts[worker] % 16 == 1 and len(samples[worker]) < 1_000_000:
                            samples[worker].append(elapsed)
                except Exception as error:  # Report failed requests rather than hiding them.
                    failures.append(repr(error))
                finally:
                    connection.close()

            def observe():
                previous, durable, newest, next_rss = None, [0] * clients, 0, 0
                if persist and server.path.exists():
                    stat = server.path.stat()
                    previous = (stat.st_ino, stat.st_mtime_ns)
                    durable, newest = progress(json.loads(server.path.read_bytes())["data"], clients)
                while not done.wait(0.1):
                    now = time.monotonic_ns()
                    if persist and server.path.exists():
                        stat = server.path.stat()
                        identity = (stat.st_ino, stat.st_mtime_ns)
                        if identity != previous:
                            try:
                                raw = server.path.read_bytes()
                                checkpoint = json.loads(raw)
                                durable, newest = progress(checkpoint["data"], clients)
                                observed["replacements_seen"] += 1
                                observed["manifest_bytes"] = len(raw)
                                observed["manifest_bytes_written_seen"] += len(raw)
                                previous = identity
                            except (OSError, ValueError) as error:
                                observed["parse_errors"].append(repr(error))
                    if persist:
                        age = (now - newest) / 1e6 if newest else (time.perf_counter() - started) * 1000
                        observed["max_checkpoint_age_ms"] = max(observed["max_checkpoint_age_ms"], age)
                        observed["max_requests_ahead"] = max(
                            observed["max_requests_ahead"], max(0, sum(counts) - sum(durable)))
                    if time.perf_counter() >= next_rss:
                        result = subprocess.run(["ps", "-o", "rss=", "-p", str(server.proc.pid)],
                                                capture_output=True, text=True, check=False)
                        if result.stdout.strip():
                            observed["peak_rss_kib"] = max(observed["peak_rss_kib"], int(result.stdout))
                        next_rss = time.perf_counter() + 1

            def observe_guarded():
                try:
                    observe()
                except Exception as error:
                    observed["parse_errors"].append(repr(error))

            with concurrent.futures.ThreadPoolExecutor(max_workers=clients) as pool:
                jobs = [pool.submit(client, worker) for worker in range(clients)]
                observer = threading.Thread(target=observe_guarded)
                started = time.perf_counter()
                driver_cpu = time.process_time()
                deadline = started + seconds
                observer.start()
                barrier.wait()
                for job in jobs:
                    job.result()
                elapsed = time.perf_counter() - started
                driver_cpu = time.process_time() - driver_cpu
                done.set()
                observer.join()
            if failures or observed["parse_errors"]:
                raise RuntimeError({"requests": failures, "observer": observed["parse_errors"]})
            before = snapshot(server.port)
            assert len(before["messages"]) == 1024
            shutdown_ms = server.stop(crash=crash)
            result = {"clients": clients, "body_bytes": None if unicode_text else size,
                      "body_characters": size, "unicode_text": unicode_text, "media_mib": media_mib,
                      "persist": persist, "termination": "kill" if crash else "graceful",
                      "seconds": elapsed, "accepted": sum(counts), "errors": len(failures),
                      "requests_per_second": sum(counts) / elapsed,
                      "driver_cpu_seconds": driver_cpu,
                      "request_latency": percentiles([v for values in samples for v in values]),
                      "checkpoint_observer": observed, "shutdown_ms": shutdown_ms}
            if persist:
                raw = server.path.read_bytes()
                saved = json.loads(raw)["data"]
                durable, _ = progress(saved, clients)
                live_ids = {message["id"] for message in before["messages"]}
                saved_ids = {message["id"] for message in saved["messages"]}
                result["live_retained_messages_absent_from_checkpoint"] = len(live_ids - saved_ids)
                result["checkpoint_messages_evicted_from_live_window"] = len(saved_ids - live_ids)
                result["acknowledged_newer_than_checkpoint"] = sum(counts) - sum(durable)
                result["workers_missing_from_checkpoint"] = [i for i, n in enumerate(durable) if n == 0]
                result["manifest_bytes"] = len(raw)
                result["restart_ready_ms"] = server.start()
                restored = snapshot(server.port)
                assert restored["messages"] == saved["messages"]
                assert restored["media"] == saved["media"]
                if not crash:
                    assert restored["messages"] == before["messages"]
                    assert durable == counts
                for media_id, digest in expected_media.items():
                    metadata = json.loads(request(server.port, "GET", "/v26.0/" + media_id))
                    url = urlsplit(metadata["url"])
                    data = request(server.port, "GET", url.path + "?" + url.query)
                    assert hashlib.sha256(data).hexdigest() == digest
                result["verified_retained_messages"] = len(restored["messages"])
                result["verified_media_files"] = len(expected_media)
            return result
        finally:
            server.stop()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=Path("target/release/palomar"))
    parser.add_argument("--seconds", type=float, default=12)
    parser.add_argument("--clients", type=int, nargs="+", default=[1, 8, 32])
    parser.add_argument("--body-characters", "--body-bytes", type=int, nargs="+", default=[256, 4096])
    parser.add_argument("--unicode-text", action="store_true",
                        help="fill with four-byte Unicode code points instead of ASCII")
    parser.add_argument("--repeats", type=int, default=2)
    parser.add_argument("--media-mib", type=int, default=64)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    if args.seconds < 11 or args.repeats < 1 or not all(0 < c <= 128 for c in args.clients):
        parser.error("use at least 11 seconds, positive repeats and 1-128 clients")
    if not all(64 <= size <= 4096 for size in args.body_characters) or not 0 <= args.media_mib <= 128:
        parser.error("body sizes must be 64-4096 characters and media 0-128 MiB")
    binary = args.binary.resolve(strict=True)
    report = {"platform": platform.platform(), "python": platform.python_version(),
              "binary_sha256": hashlib.sha256(binary.read_bytes()).hexdigest(),
              "notes": "Closed-loop loopback HTTP load, one Python thread/connection per client; "
              "latency sampled every 16 requests. Driver/GIL and host can limit throughput. "
              "100ms checkpoint observer reads only changed manifests; RSS sampled each second. "
              "Rewrite bytes are observed logical bytes, excluding shutdown and filesystem amplification. "
              "Checkpoint age uses the newest retained request's client-side monotonic timestamp. "
              "Requests ahead use per-client sequence watermarks; missing workers make this an upper bound. "
              "Warm local filesystem, inbound text and no callback delivery. Startup includes process and readiness polling. "
              "Kill occurs after load drains and a live snapshot; this is one process crash, not a power-loss proof.",
              "cases": []}
    cases = [(c, size, 0, False) for size in args.body_characters for c in args.clients]
    if args.media_mib:
        cases.append((max(args.clients), max(args.body_characters), args.media_mib, False))
    for repeat in range(args.repeats):
        for index, (clients, size, media, crash) in enumerate(cases):
            # Alternate order across pairs/repeats to reduce systematic warm-up bias.
            for persist in ([False, True] if (repeat + index) % 2 == 0 else [True, False]):
                result = run_case(binary, clients, size, args.seconds, persist, media, crash, args.unicode_text)
                result["repeat"] = repeat + 1
                report["cases"].append(result)
                args.output.write_text(json.dumps(report, indent=2) + "\n")
                print(json.dumps(result), flush=True)
    result = run_case(binary, max(args.clients), max(args.body_characters), args.seconds,
                      True, 0, True, args.unicode_text)
    result["repeat"] = "crash-probe"
    report["cases"].append(result)
    args.output.write_text(json.dumps(report, indent=2) + "\n")
    print(json.dumps(result), flush=True)


if __name__ == "__main__":
    main()
