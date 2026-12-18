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

it("accepts Rust-serialized interactive messages of every newer type", () => {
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
  expect(events).toHaveLength(9);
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

it("accepts Rust-serialized authentication templates and their OTP messages", () => {
  const samples = JSON.parse(
    readFileSync(
      new URL(
        "../../tests/fixtures/protocol-authentication.json",
        import.meta.url,
      ),
      "utf8",
    ),
  ) as unknown[];
  const [template, message] = samples.map((sample) =>
    parseEvent(JSON.stringify(sample)),
  );
  expect(template?.type).toBe("template_changed");
  expect(message?.type).toBe("message_changed");
  if (message?.type !== "message_changed") return;
  expect(message.data.template?.buttons).toEqual([
    { type: "otp", text: "Copy code", code: "J$FpnYnP" },
    {
      type: "quick_reply",
      text: "I didn't request a code",
      payload: "DID_NOT_REQUEST_CODE",
    },
  ]);
});

it("accepts Rust-serialized template buttons, offers and tap targets", () => {
  const samples = JSON.parse(
    readFileSync(
      new URL(
        "../../tests/fixtures/protocol-template-buttons.json",
        import.meta.url,
      ),
      "utf8",
    ),
  ) as unknown[];
  const events = samples.map((sample) => parseEvent(JSON.stringify(sample)));
  expect(events.map((event) => event.type)).toEqual([
    "template_changed",
    "template_changed",
    "template_changed",
    "template_changed",
    "message_changed",
    "message_changed",
    "message_changed",
    "message_changed",
    "call_changed",
  ]);
  const [buttons, permission, offer] = events
    .slice(4, 7)
    .map((event) =>
      event.type === "message_changed" ? event.data.template : undefined,
    );
  expect(buttons?.buttons).toEqual([
    { type: "flow", text: "Open flow!" },
    {
      type: "voice_call",
      text: "Call Now",
      ttl_minutes: 100,
      payload: "payload data",
    },
    { type: "request_contact_info" },
  ]);
  expect(buttons?.flow?.screen).toBe("WELCOME");
  expect(permission?.call_permission_request).toBe(true);
  expect(offer?.limited_time_offer).toEqual({
    text: "Expiring offer!",
    has_expiration: true,
    expiration_time_ms: 1698562800000,
  });
  expect(offer?.tap_target_configuration).toEqual([
    { url: "https://www.luckyshrubs.com/", title: "Offer Details" },
  ]);
  const call = events[8];
  expect(call?.type === "call_changed" && call.data.cta_payload).toBe(
    "payload data",
  );
  const booking = events[7];
  expect(
    booking?.type === "message_changed" && booking.data.template?.buttons?.[0],
  ).toEqual({
    type: "booking_status",
    text: "View details",
    booking: {
      start_datetime: "2026-03-15T09:00:00-07:00",
      location: "123 Main St",
      booking_url: "https://example.com/booking/ABC",
      notes: "Please arrive early.",
    },
  });
  const malformed = structuredClone(samples[7]) as {
    data: { template: { buttons: { booking: { start_datetime: unknown } }[] } };
  };
  malformed.data.template.buttons[0]!.booking.start_datetime = 42;
  expect(() => parseEvent(JSON.stringify(malformed))).toThrow();
});

it("accepts Rust-serialized catalog, product and carousel templates", () => {
  const samples = JSON.parse(
    readFileSync(
      new URL(
        "../../tests/fixtures/protocol-catalog-templates.json",
        import.meta.url,
      ),
      "utf8",
    ),
  ) as unknown[];
  const events = samples.map((sample) => parseEvent(JSON.stringify(sample)));
  expect(events.map((event) => event.type)).toEqual([
    ...Array(5).fill("template_changed"),
    ...Array(5).fill("message_changed"),
  ]);
  const media = events[3];
  expect(
    media?.type === "template_changed" &&
      media.data.components[1]?.type === "CAROUSEL" &&
      media.data.components[1].cards.length,
  ).toBe(2);
  const [catalog, single, multi, cards, products] = events
    .slice(5)
    .map((event) =>
      event.type === "message_changed" ? event.data.template : undefined,
    );
  expect(catalog?.buttons).toEqual([
    {
      type: "catalog",
      text: "View catalog",
      thumbnail_product_retailer_id: "2lc20305pt",
    },
  ]);
  expect(single?.header_attachment).toEqual({
    type: "product",
    product: {
      product_retailer_id: "nqryix03ez",
      catalog_id: "1000000000000301",
    },
  });
  expect(multi?.buttons?.[0]?.type).toBe("mpm");
  expect(cards?.carousel?.map((card) => card.body)).toEqual([
    "Meet aloe",
    "Meet echeveria",
  ]);
  expect(cards?.carousel?.[1]?.buttons?.[0]).toEqual({
    type: "quick_reply",
    text: "Send me more like this!",
    payload: "more-echeveria",
  });
  expect(products?.carousel).toHaveLength(3);
  expect(products?.carousel?.[2]?.header.type).toBe("product");
});

it("rejects malformed local callback scenario metadata", () => {
  const hook = {
    id: 1,
    type: "webhook_recorded",
    data: {
      id: "hook",
      timestamp: "1000",
      status: "dropped",
      body: "{}",
      endpoint: null,
      headers: {},
      attempts: [],
      total_attempts: 0,
      scenario: {
        seed: 42,
        sequence: 1,
        delay_ms: 0,
        copies: 0,
        dropped: true,
      },
    },
  };
  expect(parseEvent(JSON.stringify(hook)).type).toBe("webhook_recorded");
  for (const change of [
    { copies: 3 },
    { dropped: false },
    { delay_ms: 60001 },
    { seed: -1 },
    { sequence: 0 },
  ]) {
    expect(() =>
      parseEvent(
        JSON.stringify({
          ...hook,
          data: {
            ...hook.data,
            scenario: { ...hook.data.scenario, ...change },
          },
        }),
      ),
    ).toThrow();
  }
});

it("accepts observed journals and rejects inconsistent or oversized histories", () => {
  const samples = JSON.parse(
    readFileSync(
      new URL(
        "../../tests/fixtures/protocol-status-journal.json",
        import.meta.url,
      ),
      "utf8",
    ),
  ) as { data: Record<string, unknown> }[];
  const sample = samples[0]!;
  expect(() => parseEvent(JSON.stringify(sample))).not.toThrow();
  const entry = { status: "sent", timestamp: 1700000005, origin: "transition" };
  for (const journal of [
    null,
    {},
    { complete: true, entries: [] },
    { complete: false, entries: Array(6).fill(entry) },
    { complete: true, entries: [entry] },
    { complete: false, entries: [{ ...entry, origin: "recovery" }] },
    { complete: false, entries: [{ ...entry, origin: ["transition"] }] },
    { complete: false, entries: [{ ...entry, timestamp: "1700000005" }] },
    { complete: false, entries: [entry, entry] },
    { complete: false, entries: [{ ...entry, error_code: 100 }] },
  ]) {
    expect(() =>
      parseEvent(
        JSON.stringify({
          ...sample,
          data: { ...sample.data, status_journal: journal },
        }),
      ),
    ).toThrow();
  }
  const recovery = {
    ...sample,
    data: {
      ...sample.data,
      status: "failed",
      error: {
        code: 131000,
        title: "Restarted",
        message: "Restarted",
        error_data: { details: "Interrupted" },
      },
      status_journal: {
        complete: false,
        entries: [
          {
            status: "failed",
            timestamp: 1700000020,
            origin: "recovery",
            error_code: 131000,
          },
        ],
      },
    },
  };
  expect(() => parseEvent(JSON.stringify(recovery))).not.toThrow();
});

it("accepts a frozen expected identity hash and rejects malformed hash fields", () => {
  const samples = JSON.parse(
    readFileSync(
      new URL("../../tests/fixtures/protocol-identity.json", import.meta.url),
      "utf8",
    ),
  ) as { data: Record<string, unknown> }[];
  const sample = samples[0]!;
  const event = parseEvent(JSON.stringify(sample));
  expect(
    event.type === "message_changed" && event.data.recipient_identity_key_hash,
  ).toBe("opaque-fixture");
  for (const hash of [42, null, {}, []]) {
    expect(() =>
      parseEvent(
        JSON.stringify({
          ...sample,
          data: { ...sample.data, recipient_identity_key_hash: hash },
        }),
      ),
    ).toThrow();
  }
});
