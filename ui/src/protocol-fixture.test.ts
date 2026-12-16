import { readFileSync } from "node:fs";
import { expect, it } from "vitest";
import { parseEvent } from "./protocol";
import { snapshot } from "./test/fixtures";
it("accepts every Rust-serialized event sample", () => {
  const samples = JSON.parse(
    readFileSync(
      new URL("../../tests/fixtures/protocol-events.json", import.meta.url),
      "utf8",
    ),
  ) as unknown[];
  const events = samples.map((sample) => parseEvent(JSON.stringify(sample)));
  expect(events).toHaveLength(29);
  expect(new Set(events.map((event) => event.type)).size).toBe(events.length);
});
it("rejects snapshots with a phone missing its WABA owner", () => {
  const data = structuredClone(snapshot);
  const phone = Object.values(data.data.phone_numbers)[0]!;
  Reflect.deleteProperty(phone, "waba_id");
  expect(() =>
    parseEvent(
      JSON.stringify({
        id: 1,
        type: "snapshot",
        data: { state: data, missed_events: 0 },
      }),
    ),
  ).toThrow();
});

it("rejects malformed synthetic capture provenance and field-version maps", () => {
  const samples = JSON.parse(
    readFileSync(
      new URL("../../tests/fixtures/protocol-events.json", import.meta.url),
      "utf8",
    ),
  ) as { type: string; data: Record<string, unknown> }[];
  const hook = samples.find((event) => event.type === "webhook_recorded")!;
  for (const test of [
    true,
    {
      field: "phone_number_quality_update",
      version: "v26.0",
      scenario: "onboarding",
      phone_number_id: 42,
    },
    { field: "messages", version: 26, scenario: "received" },
    { field: {}, version: "v26.0", scenario: "received" },
  ]) {
    expect(() =>
      parseEvent(JSON.stringify({ ...hook, data: { ...hook.data, test } })),
    ).toThrow();
  }
  const state = structuredClone(snapshot);
  const invalid = {
    ...state,
    data: {
      ...state.data,
      subscriptions: {
        ...state.data.subscriptions,
        fields: ["messages"],
        versions: { messages: 26 },
      },
    },
  };
  expect(() =>
    parseEvent(
      JSON.stringify({
        id: 1,
        type: "snapshot",
        data: { state: invalid, missed_events: 0 },
      }),
    ),
  ).toThrow();
});

it("accepts Rust-serialized Flow invitations and nfm_reply completions", () => {
  const samples = JSON.parse(
    readFileSync(
      new URL(
        "../../tests/fixtures/protocol-flow-messages.json",
        import.meta.url,
      ),
      "utf8",
    ),
  ) as unknown[];
  expect(samples.map((s) => parseEvent(JSON.stringify(s)))).toHaveLength(4);
});

it("accepts Rust-serialized voice call, address, contact request and carousel messages", () => {
  const samples = JSON.parse(
    readFileSync(
      new URL(
        "../../tests/fixtures/protocol-interactive-messages.json",
        import.meta.url,
      ),
      "utf8",
    ),
  ) as unknown[];
  const events = samples.map((s) => parseEvent(JSON.stringify(s)));
  expect(events).toHaveLength(6);
  for (const event of events)
    expect(event.type === "message_changed" && event.data.rich).toBeTruthy();
});

it("rejects a request log entry with a malformed fault rule", () => {
  const samples = JSON.parse(
    readFileSync(
      new URL("../../tests/fixtures/protocol-events.json", import.meta.url),
      "utf8",
    ),
  ) as { type: string; data: Record<string, unknown> }[];
  const logged = samples.find((event) => event.type === "request_recorded")!;
  expect(logged.data.fault).toBeDefined();
  for (const fault of [
    "rule",
    { waba_id: null, id: 7, message_type: "text", recipient: null },
    { waba_id: null, id: "1", message_type: "fax", recipient: null },
    { waba_id: null, id: "1", message_type: "text" },
  ])
    expect(() =>
      parseEvent(
        JSON.stringify({ ...logged, data: { ...logged.data, fault } }),
      ),
    ).toThrow();
});
