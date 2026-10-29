import { request as fetch, readJson } from "../../lib/api/client";
export interface Credential {
  id: string;
  name: string;
  waba_id: string;
  access: "read_only" | "read_write";
}
function record(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}
export function credential(value: unknown): value is Credential {
  return (
    record(value) &&
    typeof value.id === "string" &&
    typeof value.name === "string" &&
    typeof value.waba_id === "string" &&
    (value.access === "read_only" || value.access === "read_write")
  );
}
export async function requestCredentials(
  method: string,
  body?: unknown,
  id?: string,
  signal?: AbortSignal,
): Promise<unknown> {
  const response = await fetch(
    `/_emulator/credentials${id ? `/${encodeURIComponent(id)}` : ""}`,
    {
      method,
      headers: { "Content-Type": "application/json" },
      ...(body === undefined ? {} : { body: JSON.stringify(body) }),
      signal: signal ?? AbortSignal.timeout(10000),
    },
  );
  return readJson(response);
}
export function credentialList(value: unknown): Credential[] {
  if (
    !record(value) ||
    !Array.isArray(value.data) ||
    !value.data.every(credential)
  )
    throw new Error("Invalid credential metadata response.");
  return value.data;
}
export function issuedCredential(value: unknown): {
  data: Credential;
  access_token: string;
} {
  if (
    !record(value) ||
    !credential(value.data) ||
    typeof value.access_token !== "string" ||
    !/^palomar_scoped_[0-9a-f]{64}$/.test(value.access_token)
  )
    throw new Error("Invalid credential issuance response.");
  return { data: value.data, access_token: value.access_token };
}
