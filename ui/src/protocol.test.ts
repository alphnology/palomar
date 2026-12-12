import { describe, expect, it } from "vitest";
import { applyEvent, initialModel, parseEvent } from "./protocol";
import { snapshot } from "./test/fixtures";
import type { Message, Webhook } from "./protocol";

it("validates voice metadata and played status in snapshots and incremental events", () => {
  const message: Message = {
    id: "voice",
    phone_number_id: "1000000000000201",
    wa_id: "15551230001",
    direction: "outbound",
    body: "",
    status: "played",
    timestamp: "1700000000",
    error: null,
    callback_data: null,
    reply_to: null,
    media: {
      id: "media",
      kind: "audio",
      voice: true,
      filename: "voice.ogg",
      mime_type: "audio/ogg",
      sha256: "a".repeat(64),
      file_size: 500,
    },
  };
  for (const change of [
    message,
    { ...message, media: { ...message.media!, voice: false } },
    { ...message, media: { ...message.media!, voice: undefined } },
  ]) {
    const incremental = { id: 2, type: "message_changed", data: change };
    const full = {
      id: 1,
      type: "snapshot",
      data: {
        state: {
          ...snapshot,
          data: { ...snapshot.data, messages: [change] },
        },
        missed_events: 0,
      },
    };
    expect(parseEvent(JSON.stringify(incremental)).type).toBe(
      "message_changed",
    );
    expect(parseEvent(JSON.stringify(full)).type).toBe("snapshot");
  }
  for (const change of [
    { ...message, status: "unknown" },
    { ...message, media: { ...message.media!, voice: "true" } },
  ]) {
    expect(() =>
      parseEvent(
        JSON.stringify({ id: 2, type: "message_changed", data: change }),
      ),
    ).toThrow();
    expect(() =>
      parseEvent(
        JSON.stringify({
          id: 1,
          type: "snapshot",
          data: {
            state: {
              ...snapshot,
              data: { ...snapshot.data, messages: [change] },
            },
            missed_events: 0,
          },
        }),
      ),
    ).toThrow();
  }
});

const request = {
  id: "palomar-1",
  method: "GET",
  route: "/{version}/{id}",
  status: 200,
};

describe("live state contract", () => {
  it("updates delivery attempts without duplicating a captured webhook", () => {
    let model = applyEvent(initialModel, {
      id: 0,
      type: "snapshot",
      data: { state: snapshot, missed_events: 0 },
    });
    const captured = {
      ...webhook,
      status: "pending" as const,
      endpoint: "http://receiver.test/cb",
    };
    model = applyEvent(
      model,
      parseEvent(
        JSON.stringify({ id: 1, type: "webhook_recorded", data: captured }),
      ),
    );
    const delivered = {
      ...captured,
      status: "delivered",
      total_attempts: 1,
      attempts: [
        {
          number: 1,
          endpoint: captured.endpoint,
          timestamp: "1700000000",
          duration_ms: 25,
          status_code: 200,
          error: null,
        },
      ],
    };
    model = applyEvent(
      model,
      parseEvent(
        JSON.stringify({ id: 2, type: "webhook_updated", data: delivered }),
      ),
    );
    expect(model.snapshot?.data.webhooks).toHaveLength(1);
    expect(model.snapshot?.data.webhooks[0]?.status).toBe("delivered");
    expect(model.snapshot?.data.webhooks[0]?.attempts[0]?.status_code).toBe(
      200,
    );
    expect(model.snapshot?.data.webhooks[0]?.body).toBe(webhook.body);
  });
  it("applies subscription and fault changes to the existing snapshot", () => {
    let model = applyEvent(initialModel, {
      id: 0,
      type: "snapshot",
      data: { state: snapshot, missed_events: 0 },
    });
    const config = {
      bindings: [],
      app_callback: "http://receiver.test/cb",
      waba_callback: null,
      phone_callbacks: {},
      fields: ["messages"],
      subscribed: true,
    };
    model = applyEvent(
      model,
      parseEvent(
        JSON.stringify({ id: 1, type: "subscriptions_changed", data: config }),
      ),
    );
    model = applyEvent(
      model,
      parseEvent(
        JSON.stringify({
          id: 2,
          type: "faults_changed",
          data: [
            {
              id: "fault.1",
              recipient: null,
              message_type: "text",
              remaining: 1,
              code: 131026,
              mode: "async",
            },
          ],
        }),
      ),
    );
    expect(model.snapshot?.data.subscriptions).toEqual(config);
    expect(model.snapshot?.data.faults[0]?.remaining).toBe(1);
  });
  const message: Message = {
    id: "wamid.test.1",
    phone_number_id: "1000000000000201",
    wa_id: "15551230001",
    direction: "outbound",
    body: "Hello 🕊️",
    status: "accepted",
    timestamp: "1700000000",
    error: null,
    callback_data: null,
    reply_to: null,
  };
  const webhook: Webhook = {
    id: "webhook.1",
    timestamp: "1700000000",
    status: "no_endpoint",
    endpoint: null,
    attempts: [],
    total_attempts: 0,
    headers: { "X-Hub-Signature-256": `sha256=${"0".repeat(64)}` },
    body: '{"text":"Hello 🕊️"}',
  };
  it("applies message transitions in place and preserves history ordering", () => {
    let model = applyEvent(initialModel, {
      id: 0,
      type: "snapshot",
      data: { state: snapshot, missed_events: 0 },
    });
    const event = parseEvent(
      JSON.stringify({ id: 1, type: "message_changed", data: message }),
    );
    model = applyEvent(model, event);
    model = applyEvent(
      model,
      parseEvent(
        JSON.stringify({
          id: 2,
          type: "message_changed",
          data: { ...message, status: "delivered" },
        }),
      ),
    );
    expect(model.snapshot?.data.messages).toHaveLength(1);
    expect(model.snapshot?.data.messages[0]?.status).toBe("delivered");
    expect(model.snapshot?.data.messages[0]?.body).toBe("Hello 🕊️");
  });
  it("updates online state and captures the exact signed webhook body", () => {
    let model = applyEvent(initialModel, {
      id: 0,
      type: "snapshot",
      data: { state: snapshot, missed_events: 0 },
    });
    model = applyEvent(
      model,
      parseEvent(
        JSON.stringify({
          id: 1,
          type: "session_changed",
          data: { wa_id: "15551230001", name: "Ana", online: false },
        }),
      ),
    );
    model = applyEvent(
      model,
      parseEvent(
        JSON.stringify({ id: 2, type: "webhook_recorded", data: webhook }),
      ),
    );
    expect(model.snapshot?.data.sessions["15551230001"]?.online).toBe(false);
    expect(model.snapshot?.data.webhooks[0]?.body).toBe(webhook.body);
    expect(model.snapshot?.data.webhooks[0]?.headers).toEqual(webhook.headers);
  });
  it("rejects malformed message and webhook events", () => {
    for (const event of [
      {
        id: 1,
        type: "message_changed",
        data: { ...message, status: "unknown" },
      },
      {
        id: 1,
        type: "session_changed",
        data: { wa_id: "1", name: "Ana", online: "true" },
      },
      { id: 1, type: "webhook_recorded", data: { ...webhook, body: {} } },
    ])
      expect(() => parseEvent(JSON.stringify(event))).toThrow();
  });
  it("restores state from a snapshot even after a server restart resets IDs", () => {
    const old = { ...initialModel, lastEvent: 900 };
    const event = parseEvent(
      JSON.stringify({
        id: 0,
        type: "snapshot",
        data: { state: snapshot, missed_events: 0 },
      }),
    );
    expect(
      applyEvent(old, event).snapshot?.data.sessions["15551230001"]?.name,
    ).toBe("Ana");
    expect(applyEvent(old, event).lastEvent).toBe(0);
  });
  it("ignores duplicate events and caps visible request history", () => {
    let model = applyEvent(initialModel, {
      id: 0,
      type: "snapshot",
      data: { state: snapshot, missed_events: 0 },
    });
    for (let id = 1; id <= 300; id++)
      model = applyEvent(model, {
        id,
        type: "request_recorded",
        data: { ...request, id: `request-${id}` },
      });
    expect(model.requests).toHaveLength(256);
    expect(model.requests[0]?.id).toBe("request-45");
    expect(
      applyEvent(model, { id: 300, type: "request_recorded", data: request }),
    ).toBe(model);
  });
  it("uses a recovery snapshot to replace stale data and history", () => {
    const event = parseEvent(
      JSON.stringify({
        id: 500,
        type: "snapshot",
        data: {
          state: { ...snapshot, requests: [request] },
          missed_events: 200,
        },
      }),
    );
    const model = applyEvent(initialModel, event);
    expect(model.requests).toEqual([request]);
    expect(model.missedEvents).toBe(200);
  });
  it("applies reset snapshots and retains their request history", () => {
    const event = parseEvent(
      JSON.stringify({
        id: 2,
        type: "state_reset",
        data: { ...snapshot, requests: [request] },
      }),
    );
    expect(applyEvent(initialModel, event).requests).toEqual([request]);
  });
  it.each([
    "invalid JSON",
    "{}",
    JSON.stringify({ id: -1, type: "request_recorded", data: request }),
    JSON.stringify({
      id: 1,
      type: "request_recorded",
      data: { ...request, status: 999 },
    }),
    JSON.stringify({
      id: 1,
      type: "snapshot",
      data: { state: {}, missed_events: 0 },
    }),
    JSON.stringify({
      id: 1,
      type: "snapshot",
      data: { state: snapshot, missed_events: -1 },
    }),
  ])("rejects malformed events: %s", (value) => {
    expect(() => parseEvent(value)).toThrow();
  });
});

it("removes deleted sessions without deleting conversation history", () => {
  const model = applyEvent(initialModel, {
    id: 0,
    type: "snapshot",
    data: { state: snapshot, missed_events: 0 },
  });
  const next = applyEvent(
    model,
    parseEvent(
      JSON.stringify({ id: 1, type: "session_deleted", data: "15551230001" }),
    ),
  );
  expect(next.snapshot?.data.sessions["15551230001"]).toBeUndefined();
  expect(next.snapshot?.data.messages).toEqual(snapshot.data.messages);
  expect(snapshot.data.sessions["15551230001"]).toBeDefined();
});

it("validates and applies live settings independently of resource state", () => {
  const model = applyEvent(initialModel, {
    id: 0,
    type: "snapshot",
    data: { state: snapshot, missed_events: 0 },
  });
  const settings = {
    ...snapshot.settings,
    enforce_window: true,
    sent_delay_ms: 0,
  };
  const next = applyEvent(
    model,
    parseEvent(
      JSON.stringify({ id: 1, type: "settings_changed", data: settings }),
    ),
  );
  expect(next.snapshot?.settings).toEqual(settings);
  expect(next.snapshot?.data).toBe(model.snapshot?.data);
  expect(() =>
    parseEvent(
      JSON.stringify({
        id: 2,
        type: "settings_changed",
        data: { ...settings, webhook_max_attempts: 0 },
      }),
    ),
  ).toThrow();
});

it("adds business numbers and all dependent phone state together", () => {
  const model = applyEvent(initialModel, {
    id: 0,
    type: "snapshot",
    data: { state: snapshot, missed_events: 0 },
  });
  const phone = {
    id: "2000000000000001",
    waba_id: "1000000000000101",
    display_phone_number: "+15550100002",
    verified_name: "Second business",
  };
  const settings = {
    ...snapshot.data.phone_settings["1000000000000201"]!,
    phone_number_id: phone.id,
  };
  const next = applyEvent(
    model,
    parseEvent(
      JSON.stringify({
        id: 1,
        type: "phone_created",
        data: { phone, settings },
      }),
    ),
  );
  expect(next.snapshot?.data.phone_numbers[phone.id]).toEqual(phone);
  expect(next.snapshot?.data.phone_settings[phone.id]).toEqual(settings);
  expect(next.snapshot?.data.blocked_users[phone.id]).toEqual([]);
  expect(() =>
    parseEvent(
      JSON.stringify({
        id: 2,
        type: "phone_created",
        data: { phone, settings: { ...settings, phone_number_id: "wrong" } },
      }),
    ),
  ).toThrow();
});

it("validates structured message payloads and rejects mixed content", () => {
  const base = {
    id: "m1",
    phone_number_id: "1000000000000201",
    wa_id: "15551230001",
    direction: "inbound",
    body: "Location",
    status: "delivered",
    timestamp: "1700000000",
    error: null,
    callback_data: null,
    reply_to: null,
  };
  const event = (rich: unknown) =>
    JSON.stringify({ id: 1, type: "message_changed", data: { ...base, rich } });
  expect(
    parseEvent(
      event({
        type: "location",
        data: { latitude: 19.4326, longitude: -99.1332 },
      }),
    ).type,
  ).toBe("message_changed");
  expect(() =>
    parseEvent(
      event({ type: "location", data: { latitude: 91, longitude: 0 } }),
    ),
  ).toThrow();
  expect(
    parseEvent(
      event({
        type: "contacts",
        data: [
          {
            name: { formatted_name: "Ana", first_name: "Ana" },
            phones: [{ phone: "+15551230001" }],
          },
        ],
      }),
    ).type,
  ).toBe("message_changed");
  expect(() =>
    parseEvent(
      event({ type: "contacts", data: [{ name: { formatted_name: 42 } }] }),
    ),
  ).toThrow();
});

it("distinguishes every authoritative history replacement from incremental updates", () => {
  const first = applyEvent(initialModel, {
    id: 1,
    type: "snapshot",
    data: { state: snapshot, missed_events: 0 },
  });
  const second = applyEvent(first, {
    id: 2,
    type: "snapshot",
    data: { state: snapshot, missed_events: 0 },
  });
  expect(second.snapshotVersion).toBe(first.snapshotVersion + 1);
  const reset = applyEvent(second, {
    id: 3,
    type: "state_reset",
    data: snapshot,
  });
  expect(reset.snapshotVersion).toBe(second.snapshotVersion + 1);
});
