/** Local test controls. Requests use direct loopback HTTP without proxies or redirects. */
import { request as httpRequest } from "node:http";
import { spawn } from "node:child_process";
import type { ChildProcess } from "node:child_process";
import { randomUUID } from "node:crypto";
import { resolve } from "node:path";
import { setTimeout as delay } from "node:timers/promises";

export interface Message {
  id: string;
  status: string;
  direction: string;
  body: string;
  wa_id: string;
  phone_number_id: string;
  waba_id: string;
  [key: string]: unknown;
}
export interface Capture {
  id: string;
  status: string;
  body: string;
  waba_id: string;
  [key: string]: unknown;
}
export interface RequestOptions {
  timeoutMs?: number;
  signal?: AbortSignal;
}
export interface WaitOptions extends RequestOptions {
  pollMs?: number;
}

export class ControlError extends Error {
  readonly status?: number;
  constructor(message: string, status?: number) {
    super(message);
    this.name = "ControlError";
    this.status = status;
  }
}

function duration(value: number, maximum: number): number {
  if (!Number.isFinite(value) || value <= 0 || value > maximum) {
    throw new ControlError("Invalid timeout or polling interval");
  }
  return value;
}
function origin(value: string): string {
  let url: URL;
  try {
    url = new URL(value);
  } catch {
    throw new ControlError("A literal loopback HTTP origin is required");
  }
  if (
    url.protocol !== "http:" ||
    !["127.0.0.1", "[::1]"].includes(url.hostname) ||
    url.username ||
    url.password ||
    url.port === "0" ||
    url.search ||
    url.hash ||
    url.pathname !== "/"
  ) {
    throw new ControlError("A literal loopback HTTP origin is required");
  }
  return url.origin;
}
function records<T>(value: unknown, required: string[]): T[] {
  if (
    !value ||
    typeof value !== "object" ||
    !("data" in value) ||
    !Array.isArray(value.data) ||
    !value.data.every(
      (row: unknown) =>
        row &&
        typeof row === "object" &&
        required.every(
          (key) => typeof (row as Record<string, unknown>)[key] === "string",
        ),
    )
  ) {
    throw new ControlError("Unexpected control response shape");
  }
  return value.data as T[];
}

export class Client {
  readonly baseUrl: string;
  #token: string;
  #timeout: number;
  #messages = new Set<string>();
  #captures = new Set<string>();

  /** Attach only: construction never resets state or owns an existing server. */
  constructor(
    baseUrl: string,
    options: { token?: string; timeoutMs?: number } = {},
  ) {
    this.baseUrl = origin(baseUrl);
    this.#token = options.token ?? "EMULATOR_TOKEN";
    this.#timeout = duration(options.timeoutMs ?? 3000, 30000);
  }

  async request<T = unknown>(
    method: string,
    path: string,
    body?: unknown,
    options: RequestOptions = {},
  ): Promise<T> {
    let unsafePath = true;
    try {
      unsafePath =
        path.includes("#") ||
        decodeURIComponent(path.split(/[?#]/)[0] ?? "")
          .split("/")
          .some((part) => part === "." || part === "..");
    } catch {
      /* Invalid encodings remain rejected. */
    }
    if (
      unsafePath ||
      !/^\/(?:_palomar(?:\/|$)|v\d+\.\d+\/|health$)/.test(path) ||
      path.includes("\\") ||
      new URL(path, this.baseUrl).origin !== this.baseUrl
    ) {
      throw new ControlError(
        "Only explicit local control or versioned Graph paths are allowed",
      );
    }
    const timeout = duration(options.timeoutMs ?? this.#timeout, 30000);
    const payload = body === undefined ? undefined : JSON.stringify(body);
    if (payload && Buffer.byteLength(payload) > 1024 * 1024)
      throw new ControlError("Control payload exceeds 1 MiB");
    return new Promise<T>((accept, reject) => {
      const fail = (message: string, status?: number) =>
        reject(new ControlError(message, status));
      const request = httpRequest(
        new URL(path, this.baseUrl),
        {
          method,
          agent: false,
          signal: options.signal,
          headers: {
            authorization: `Bearer ${this.#token}`,
            "content-type": "application/json",
          },
        },
        (response) => {
          let size = 0;
          const chunks: Buffer[] = [];
          response.on("data", (chunk: Buffer) => {
            size += chunk.length;
            if (size > 64 * 1024 * 1024) {
              response.destroy();
              fail("Control response exceeds 64 MiB");
            } else chunks.push(chunk);
          });
          response.on("error", () => fail("Control response interrupted"));
          response.on("end", () => {
            const status = response.statusCode ?? 0;
            if (status < 200 || status >= 300) {
              fail(`Control request failed (HTTP ${status})`, status);
              return;
            }
            try {
              accept(JSON.parse(Buffer.concat(chunks).toString("utf8")) as T);
            } catch {
              fail("Control response is not JSON");
            }
          });
        },
      );
      const timer = setTimeout(() => {
        fail("Control request deadline exceeded");
        request.destroy();
      }, timeout);
      request.on("error", () =>
        fail(
          options.signal?.aborted
            ? "Control request cancelled"
            : "Control request failed",
        ),
      );
      request.on("close", () => clearTimeout(timer));
      if (payload) request.write(payload);
      request.end();
    });
  }

  async reset(): Promise<void> {
    await this.request("POST", "/_palomar/reset");
    this.#messages.clear();
    this.#captures.clear();
  }
  inbound(waId: string, body: Record<string, unknown>): Promise<unknown> {
    return this.request(
      "POST",
      `/_palomar/sessions/${encodeURIComponent(waId)}/messages`,
      body,
    );
  }
  read(waId: string, body: Record<string, unknown> = {}): Promise<unknown> {
    return this.request(
      "POST",
      `/_palomar/sessions/${encodeURIComponent(waId)}/read`,
      body,
    );
  }
  play(waId: string, body: Record<string, unknown>): Promise<unknown> {
    return this.request(
      "POST",
      `/_palomar/sessions/${encodeURIComponent(waId)}/play`,
      body,
    );
  }
  flowAction(
    messageId: string,
    body: Record<string, unknown>,
  ): Promise<unknown> {
    return this.request(
      "POST",
      `/_palomar/flow-messages/${encodeURIComponent(messageId)}`,
      body,
    );
  }
  diagnostics(options: RequestOptions = {}): Promise<unknown> {
    return this.request("GET", "/_palomar/diagnostics", undefined, options);
  }
  async messages(options: RequestOptions = {}): Promise<Message[]> {
    return records<Message>(
      await this.request("GET", "/_palomar/conversations", undefined, options),
      [
        "id",
        "status",
        "direction",
        "body",
        "wa_id",
        "phone_number_id",
        "waba_id",
      ],
    );
  }
  async captures(options: RequestOptions = {}): Promise<Capture[]> {
    return records<Capture>(
      await this.request("GET", "/_palomar/webhooks", undefined, options),
      ["id", "status", "body", "waba_id"],
    );
  }
  waitForMessage(
    predicate: (message: Message) => boolean,
    options: WaitOptions = {},
  ): Promise<Message> {
    return this.#wait(
      (options) => this.messages(options),
      predicate,
      options,
      this.#messages,
    );
  }
  waitForWebhook(
    predicate: (capture: Capture) => boolean,
    options: WaitOptions = {},
  ): Promise<Capture> {
    return this.#wait(
      (options) => this.captures(options),
      predicate,
      options,
      this.#captures,
    );
  }
  /** Polls current retained state, not a reconstructed transition history. */
  waitForStatus(
    id: string,
    status: string,
    options: WaitOptions = {},
  ): Promise<Message> {
    return this.#wait(
      (options) => this.messages(options),
      (message) => message.id === id && message.status === status,
      options,
    );
  }
  async #wait<T extends { id: string; status: string }>(
    load: (options: RequestOptions) => Promise<T[]>,
    predicate: (value: T) => boolean,
    options: WaitOptions,
    consumed?: Set<string>,
  ): Promise<T> {
    const end = performance.now() + duration(options.timeoutMs ?? 5000, 300000);
    const poll = duration(options.pollMs ?? 25, 1000);
    let count = 0;
    while (performance.now() < end) {
      options.signal?.throwIfAborted();
      const remaining = end - performance.now();
      if (remaining <= 0) break;
      const values = await load({
        timeoutMs: Math.min(this.#timeout, remaining),
        signal: options.signal,
      });
      count = values.length;
      if (consumed) {
        const retained = new Set(values.map((value) => value.id));
        for (const id of consumed) if (!retained.has(id)) consumed.delete(id);
      }
      const match = values.find(
        (value) => !consumed?.has(value.id) && predicate(value),
      );
      if (match) {
        consumed?.add(match.id);
        return match;
      }
      await delay(
        Math.max(1, Math.min(poll, end - performance.now())),
        undefined,
        { signal: options.signal },
      );
    }
    throw new ControlError(
      `Expectation deadline exceeded (${count} retained observations; history may be evicted or reset)`,
    );
  }
}

export class Server {
  readonly client: Client;
  readonly pid: number;
  #process: ChildProcess;
  #stopping?: Promise<void>;
  private constructor(process: ChildProcess, client: Client) {
    this.#process = process;
    this.client = client;
    this.pid = process.pid!;
  }

  static async start(
    binary: string,
    options: {
      startupTimeoutMs?: number;
      token?: string;
      appSecret?: string;
      manualTime?: boolean;
      timeOriginSeconds?: number;
    } = {},
  ): Promise<Server> {
    if (
      options.timeOriginSeconds !== undefined &&
      (!options.manualTime ||
        !Number.isSafeInteger(options.timeOriginSeconds) ||
        options.timeOriginSeconds < 0 ||
        options.timeOriginSeconds > 253402300799)
    ) {
      throw new ControlError("A valid time origin requires manual time");
    }
    const deadline =
      performance.now() + duration(options.startupTimeoutMs ?? 10000, 30000);
    const token = options.token ?? randomUUID();
    const environment: NodeJS.ProcessEnv = {
      RUST_LOG: "info",
      NO_COLOR: "1",
      PALOMAR_TOKEN: token,
      PALOMAR_APP_SECRET: options.appSecret ?? randomUUID(),
    };
    for (const key of [
      "PATH",
      "SystemRoot",
      "WINDIR",
      "TMPDIR",
      "TEMP",
      "TMP",
    ]) {
      if (process.env[key] !== undefined) environment[key] = process.env[key];
    }
    const args = [
      "--host",
      "127.0.0.1",
      "--port",
      "0",
      "--auth-mode",
      "strict",
    ];
    if (options.manualTime) args.push("--manual-time");
    if (options.timeOriginSeconds !== undefined)
      args.push("--manual-time-start", String(options.timeOriginSeconds));
    const child = spawn(resolve(binary), args, {
      env: environment,
      stdio: ["ignore", "ignore", "pipe"],
    });
    let failed = false;
    let port: string | undefined;
    let tail = "";
    child.on("error", () => {
      failed = true;
    });
    child.stderr!.on("data", (chunk: Buffer) => {
      tail = (tail + chunk.toString()).slice(-8192);
      port ??= /address=127\.0\.0\.1:(\d+)\s/.exec(tail)?.[1];
    });
    let server: Server | undefined;
    try {
      while (
        performance.now() < deadline &&
        !failed &&
        child.exitCode === null &&
        child.signalCode === null
      ) {
        if (port) {
          server ??= new Server(
            child,
            new Client(`http://127.0.0.1:${port}`, { token }),
          );
          try {
            const health = await server.client.request<{
              status: string;
              service: string;
            }>("GET", "/health", undefined, {
              timeoutMs: Math.min(500, deadline - performance.now()),
            });
            if (health.status === "ok" && health.service === "palomar")
              return server;
          } catch {
            /* Wait only for this explicitly owned child's readiness. */
          }
        }
        await delay(10);
      }
      throw new ControlError(
        "Owned Palomar process did not become ready before its startup deadline",
      );
    } finally {
      if (
        !server ||
        failed ||
        child.exitCode !== null ||
        child.signalCode !== null ||
        performance.now() >= deadline
      ) {
        await stopChild(child);
      }
    }
  }

  stop(): Promise<void> {
    return (this.#stopping ??= stopChild(this.#process));
  }
  async [Symbol.asyncDispose](): Promise<void> {
    await this.stop();
  }
}

async function stopChild(child: ChildProcess): Promise<void> {
  if (!child.pid || child.exitCode !== null || child.signalCode !== null)
    return;
  const wait = (milliseconds: number): Promise<boolean> =>
    new Promise((accept) => {
      const exited = () => {
        clearTimeout(timer);
        accept(true);
      };
      const timer = setTimeout(() => {
        child.off("exit", exited);
        accept(false);
      }, milliseconds);
      child.once("exit", exited);
    });
  const graceful = wait(3000);
  child.kill("SIGINT");
  if (!(await graceful)) {
    const killed = wait(3000);
    child.kill("SIGKILL");
    if (!(await killed))
      throw new ControlError("Owned Palomar process did not stop");
  }
}
