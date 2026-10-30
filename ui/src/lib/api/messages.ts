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

/** The message, media, or resource ID a Graph response returned, if any. */
export function resultId(value: unknown): string | undefined {
  if (typeof value !== "object" || value === null) return undefined;
  const record = value as { messages?: { id?: unknown }[]; id?: unknown };
  const id = record.messages?.[0]?.id ?? record.id;
  return typeof id === "string" ? id : undefined;
}

export function failure(error: unknown): string {
  return error instanceof Error
    ? error.message
    : "Could not reach the emulator. Try again.";
}
