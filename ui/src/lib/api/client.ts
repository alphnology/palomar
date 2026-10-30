const object = (value: unknown): value is Record<string, unknown> =>
  typeof value === "object" && value !== null;
export class ApiError extends Error {
  readonly status: number;
  constructor(message: string, status: number) {
    super(message);
    this.name = "ApiError";
    this.status = status;
  }
}
export async function checked(response: Response): Promise<Response> {
  if (response.ok) return response;
  const value: unknown = await response.json().catch(() => null);
  const error = object(value) && object(value.error) ? value.error : null;
  const details =
    error && object(error.error_data) ? error.error_data.details : null;
  // Keep Meta's "(#code) title" so the portal shows what an SDK would see.
  const title = typeof error?.message === "string" ? error.message : null;
  const detail = typeof details === "string" && details.trim() ? details : null;
  const message =
    title && detail
      ? `${title}: ${detail}`
      : (title ??
        detail ??
        `The emulator rejected this request (HTTP ${response.status}).`);
  throw new ApiError(message, response.status);
}
export async function request(
  path: string,
  init: RequestInit = {},
): Promise<Response> {
  if (
    !path.startsWith("/") ||
    path.startsWith("//") ||
    /[\\\u0000-\u0020\u007f]/u.test(path)
  )
    throw new Error("Requests must use a local API path.");
  const timeout = AbortSignal.timeout(30000);
  return checked(
    await globalThis.fetch(path, {
      ...init,
      signal: init.signal ? AbortSignal.any([init.signal, timeout]) : timeout,
    }),
  );
}
export async function readJson(response: Response): Promise<unknown> {
  if (response.status === 204 || response.status === 205) return null;
  const text = await response.text();
  if (!text.trim()) return null;
  try {
    return JSON.parse(text) as unknown;
  } catch {
    throw new ApiError(
      "The emulator returned an invalid JSON response.",
      response.status,
    );
  }
}
export async function controlRequest(
  path: string,
  method: string,
  body?: unknown,
): Promise<unknown> {
  return readJson(
    await request(path, {
      method,
      headers: { "Content-Type": "application/json" },
      ...(body === undefined ? {} : { body: JSON.stringify(body) }),
    }),
  );
}
