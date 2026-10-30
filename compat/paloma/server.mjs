import { spawn } from "node:child_process";
import { resolve } from "node:path";
import { stripVTControlCharacters } from "node:util";
import { TOKEN } from "./cases.mjs";
export const SECRET = "palomar-compatibility-secret";

export async function startServer() {
  const executable = resolve(
    process.env.PALOMAR_BIN ??
      `target/debug/palomar${process.platform === "win32" ? ".exe" : ""}`,
  );
  const child = spawn(
    executable,
    [
      "--host",
      "127.0.0.1",
      "--port",
      "0",
      "--auth-mode",
      "strict",
      "--sent-delay-ms",
      "0",
      "--delivered-delay-ms",
      "0",
      "--no-auto-review-templates",
      "--webhook-retry-delay-ms",
      "10",
    ],
    {
      stdio: ["ignore", "ignore", "pipe"],
      env: {
        PATH: process.env.PATH ?? "",
        ...(process.env.SystemRoot
          ? { SystemRoot: process.env.SystemRoot }
          : {}),
        PALOMAR_TOKEN: TOKEN,
        PALOMAR_APP_SECRET: SECRET,
        RUST_LOG: "info",
        NO_COLOR: "1",
      },
    },
  );
  let stderr = "";
  const closed = new Promise((resolve) => child.once("close", resolve));
  const stop = async () => {
    if (child.exitCode === null && child.signalCode === null)
      child.kill("SIGTERM");
    const timer = setTimeout(() => child.kill("SIGKILL"), 5000);
    try {
      await closed;
    } finally {
      clearTimeout(timer);
    }
  };
  try {
    const base = await new Promise((resolve, reject) => {
      const timeout = setTimeout(
        () => reject(new Error(`Palomar startup timed out: ${stderr}`)),
        10000,
      );
      const finish = (error, value) => {
        clearTimeout(timeout);
        error ? reject(error) : resolve(value);
      };
      child.once("error", (error) => finish(error));
      child.once("exit", (code) =>
        finish(new Error(`Palomar exited (${code}): ${stderr}`)),
      );
      child.stderr.on("data", (chunk) => {
        stderr = (stderr + stripVTControlCharacters(chunk.toString())).slice(
          -65536,
        );
        const address = stderr.match(/address=127\.0\.0\.1:(\d+)(?=\s)/);
        if (address) finish(null, `http://127.0.0.1:${address[1]}`);
      });
    });
    return { base, stop };
  } catch (error) {
    await stop();
    throw error;
  }
}
export async function request(
  base,
  path,
  body,
  method = body === undefined ? "GET" : "POST",
) {
  const response = await fetch(new URL(path, base), {
    method,
    headers: {
      Authorization: `Bearer ${TOKEN}`,
      "Content-Type": "application/json",
    },
    ...(body === undefined ? {} : { body: JSON.stringify(body) }),
    signal: AbortSignal.timeout(5000),
  });
  const value = await response.json();
  if (!response.ok)
    throw new Error(
      `${method} ${path} failed (${response.status}): ${JSON.stringify(value)}`,
    );
  return value;
}
export async function until(read, predicate) {
  const deadline = Date.now() + 5000;
  while (Date.now() < deadline) {
    const value = await read();
    if (predicate(value)) return value;
    await new Promise((resolve) => setTimeout(resolve, 10));
  }
  throw new Error(
    "The expected observable state did not arrive within five seconds.",
  );
}
