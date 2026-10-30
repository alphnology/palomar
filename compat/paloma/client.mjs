import { execFile, execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { isAbsolute, resolve } from "node:path";
import { promisify } from "node:util";
import { PHONE, WABA, TOKEN } from "./cases.mjs";

export function binary() {
  if (!process.env.PALOMAR_PALOMA_BIN)
    throw new Error("Set PALOMAR_PALOMA_BIN to the actual Paloma executable.");
  return resolve(process.env.PALOMAR_PALOMA_BIN);
}
export function identity() {
  const path = binary();
  return {
    version: execFileSync(path, ["--version"], {
      encoding: "utf8",
      timeout: 10000,
    }).trim(),
    sha256: createHash("sha256").update(readFileSync(path)).digest("hex"),
  };
}
function command(
  args,
  {
    config,
    base,
    token = TOKEN,
    phone = PHONE,
    waba = WABA,
    dryRun = false,
  } = {},
) {
  if (typeof config !== "string" || !isAbsolute(config))
    throw new Error(
      "Compatibility clients require an explicit isolated config path.",
    );
  const url = new URL(base);
  if (
    url.protocol !== "http:" ||
    url.hostname !== "127.0.0.1" ||
    url.username ||
    url.password
  )
    throw new Error(
      "Compatibility clients must use this runner's loopback HTTP origin.",
    );
  const env = {
    PATH: process.env.PATH ?? "",
    ...(process.env.SystemRoot ? { SystemRoot: process.env.SystemRoot } : {}),
    PALOMA_CONFIG: config,
    PALOMA_TOKEN: token,
    PALOMA_PHONE_NUMBER_ID: phone,
    PALOMA_WABA_ID: waba,
    PALOMA_API_VERSION: "v26.0",
    PALOMA_GRAPH_URL: base,
    NO_COLOR: "1",
  };
  return {
    args: [
      "--output",
      "json",
      "--yes",
      ...(dryRun ? ["--dry-run"] : []),
      ...args,
    ],
    options: {
      env,
      encoding: "utf8",
      timeout: 15000,
      maxBuffer: 1024 * 1024,
    },
  };
}
function result(stdout) {
  return {
    code: 0,
    value: stdout.trim() ? JSON.parse(stdout) : null,
    stderr: "",
  };
}
function failure(error) {
  if (typeof error.code !== "number" && typeof error.status !== "number")
    throw error;
  return {
    code: error.status ?? error.code,
    value: null,
    stderr: String(error.stderr),
  };
}
export async function invokeAsync(args, options) {
  const cmd = command(args, options);
  try {
    return result(
      (await promisify(execFile)(binary(), cmd.args, cmd.options)).stdout,
    );
  } catch (error) {
    return failure(error);
  }
}
