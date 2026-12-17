import { request, readJson } from "../../lib/api/client";
export interface WebhookField {
  name: string;
  description: string;
  versions: string[];
  live: boolean;
  requires_phone: boolean;
  /** Flow samples name one of the account's Flows. */
  requires_flow?: boolean;
  scenarios: string[];
}
const record = (value: unknown): value is Record<string, unknown> =>
  typeof value === "object" && value !== null && !Array.isArray(value);
const strings = (value: unknown): value is string[] =>
  Array.isArray(value) && value.every((entry) => typeof entry === "string");
export function fieldCatalog(value: unknown): WebhookField[] {
  if (
    !record(value) ||
    !Array.isArray(value.data) ||
    value.data.length > 64 ||
    !value.data.every(
      (field) =>
        record(field) &&
        typeof field.name === "string" &&
        typeof field.description === "string" &&
        strings(field.versions) &&
        field.versions.length > 0 &&
        typeof field.live === "boolean" &&
        typeof field.requires_phone === "boolean" &&
        (field.requires_flow === undefined ||
          typeof field.requires_flow === "boolean") &&
        strings(field.scenarios),
    )
  )
    throw new Error("Invalid webhook field catalog.");
  return value.data as WebhookField[];
}
export interface TestCommand {
  field: string;
  version: string;
  scenario: string;
  waba_id: string;
  phone_number_id?: string;
  flow_id?: string;
}
export interface TestPreview {
  body: string;
  endpoint: string | null;
  subscribed: boolean;
}
export function testPreview(value: unknown): TestPreview {
  if (
    !record(value) ||
    typeof value.body !== "string" ||
    !(value.endpoint === null || typeof value.endpoint === "string") ||
    typeof value.subscribed !== "boolean"
  )
    throw new Error("Invalid webhook preview.");
  return value as unknown as TestPreview;
}
export async function loadFields(signal: AbortSignal) {
  return fieldCatalog(
    await readJson(await request("/_palomar/webhook-fields", { signal })),
  );
}
async function jsonCommand(
  path: string,
  method: string,
  body: unknown,
  signal?: AbortSignal,
) {
  return readJson(
    await request(path, {
      method,
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(body),
      signal,
    }),
  );
}
export function saveFields(settings: {
  fields: string[];
  versions: Record<string, string>;
}) {
  return jsonCommand("/_palomar/webhook-fields", "PUT", settings);
}
export async function previewTest(command: TestCommand, signal: AbortSignal) {
  return testPreview(
    await jsonCommand(
      "/_palomar/webhook-tests/preview",
      "POST",
      command,
      signal,
    ),
  );
}
export async function sendTest(command: TestCommand): Promise<string> {
  const value = await jsonCommand("/_palomar/webhook-tests", "POST", command);
  if (!record(value) || typeof value.data !== "string")
    throw new Error("Invalid webhook test capture response.");
  return value.data;
}
