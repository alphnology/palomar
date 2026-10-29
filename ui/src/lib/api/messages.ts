import { request as fetch, readJson } from "./client";
export async function sendJson(
  path: string,
  method: string,
  body: unknown,
  token?: string,
): Promise<unknown> {
  const response = await fetch(path, {
    method,
    headers: {
      "Content-Type": "application/json",
      ...(token ? { Authorization: `Bearer ${token}` } : {}),
    },
    body: JSON.stringify(body),
    signal: AbortSignal.timeout(10000),
  });
  return readJson(response);
}

export function failure(error: unknown): string {
  return error instanceof Error
    ? error.message
    : "Could not reach the emulator. Try again.";
}
