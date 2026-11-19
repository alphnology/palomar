import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, expect, it, vi } from "vitest";
import { Portal, Simulator } from "./app";
import { initialModel } from "./protocol";
import { snapshot } from "./test/fixtures";
import { WebhookJournal } from "./messaging";
import {
  CallbackSettings,
  DeliveryDetails,
} from "./features/webhooks/CallbackSettings";
import type { Message, Snapshot } from "./protocol";

afterEach(() => vi.unstubAllGlobals());
it("renders seeded users and message controls", () => {
  const html = renderToStaticMarkup(
    createElement(Simulator, { model: { ...initialModel, snapshot } }),
  );
  expect(html).toContain("Ana");
  expect(html).toContain("Ben");
  expect(html).toContain("Message from Ana");
  expect(html).toContain("Go offline");
  expect(html).toContain("Mark read");
  expect(html).toContain("disabled");
});
it("renders resource IDs and keeps reset unavailable until connected", () => {
  vi.stubGlobal("window", { location: { origin: "http://127.0.0.1:5173" } });
  const html = renderToStaticMarkup(
    createElement(Portal, {
      model: { ...initialModel, snapshot },
      connected: false,
    }),
  );
  expect(html).toContain("1000000000000201");
  expect(html).toContain("http://127.0.0.1:4590");
  const settings = renderToStaticMarkup(
    createElement(Portal, {
      model: { ...initialModel, snapshot },
      connected: false,
      page: "settings",
    }),
  );
  expect(settings).toContain("Restore seeded state");
  expect(settings).toContain("disabled");
});

it("renders delivered conversation text and read state without treating text as HTML", () => {
  const state = {
    ...snapshot,
    data: {
      ...snapshot.data,
      messages: [
        {
          id: "m1",
          phone_number_id: "1000000000000201",
          wa_id: "15551230001",
          direction: "outbound" as const,
          body: "<script>hello</script>",
          status: "read" as const,
          timestamp: "1700000000",
          error: null,
          callback_data: null,
          reply_to: null,
        },
        {
          id: "m2",
          phone_number_id: "1000000000000201",
          wa_id: "15551230001",
          direction: "outbound" as const,
          body: "Failed example",
          status: "failed" as const,
          timestamp: "1700000000",
          error: {
            code: 131047,
            title: "Re-engagement message",
            message: "Re-engagement message",
            error_data: { details: "Window closed" },
          },
          callback_data: null,
          reply_to: null,
        },
      ],
    },
  };
  const html = renderToStaticMarkup(
    createElement(Simulator, {
      model: { ...initialModel, snapshot: state },
      connected: true,
    }),
  );
  expect(html).toContain("Read ✓✓");
  expect(html).not.toContain("Failed example");
  expect(html).toContain("&lt;script&gt;hello&lt;/script&gt;");
  expect(html).not.toContain("<script>hello</script>");
});

it.each(["accepted", "sent", "failed"] as const)(
  "keeps %s business texts off recipient phones",
  (status) => {
    const message: Message = {
      id: "pending",
      phone_number_id: "1000000000000201",
      wa_id: "15551230001",
      direction: "outbound",
      body: "Not received by Ana",
      status,
      timestamp: "1700000000",
      error: null,
      callback_data: null,
      reply_to: null,
    };
    const state: Snapshot = {
      ...snapshot,
      data: { ...snapshot.data, messages: [message] },
    };
    const html = renderToStaticMarkup(
      createElement(Simulator, {
        model: { ...initialModel, snapshot: state },
        connected: true,
      }),
    );
    expect(html).not.toContain("Not received by Ana");
  },
);

it("renders captured webhook bytes and signature headers for inspection", () => {
  const state = {
    ...snapshot,
    data: {
      ...snapshot.data,
      webhooks: [
        {
          id: "webhook.1",
          timestamp: "1700000000",
          status: "no_endpoint" as const,
          endpoint: null,
          attempts: [],
          total_attempts: 0,
          headers: { "X-Hub-Signature-256": "sha256=fixture" },
          body: '{"text":"Hola 🕊️"}',
        },
      ],
    },
  };
  const html = renderToStaticMarkup(createElement(WebhookJournal, { state }));
  expect(html).toContain("X-Hub-Signature-256: sha256=fixture");
  expect(html).toContain("Hola 🕊️");
  expect(html).toContain("delivery attempts and redelivery");
});

it("disables duplicate redelivery while a run is active and renders its results", () => {
  const webhook = {
    id: "webhook.1",
    timestamp: "1700000000",
    status: "retrying" as const,
    headers: {},
    body: "{}",
    endpoint: "http://receiver.test/cb",
    total_attempts: 1,
    attempts: [
      {
        number: 1,
        timestamp: "1700000000",
        duration_ms: 100,
        status_code: 500,
        error: null,
        endpoint: "http://receiver.test/cb",
      },
    ],
  };
  const active = renderToStaticMarkup(
    createElement(DeliveryDetails, { webhook, connected: true }),
  );
  expect(active).toContain("disabled");
  expect(active).toContain("500");
  expect(active).toContain("100");
  const done = renderToStaticMarkup(
    createElement(DeliveryDetails, {
      webhook: { ...webhook, status: "delivered" },
      connected: true,
    }),
  );
  expect(done).not.toContain("disabled");
  expect(done).toContain("Redeliver");
});

it("renders callback scopes and keeps verification unavailable while disconnected", () => {
  const html = renderToStaticMarkup(
    createElement(CallbackSettings, { state: snapshot, connected: false }),
  );
  expect(html).toContain("WABA override");
  expect(html).toContain("Business phone override");
  expect(html).toContain('type="password"');
  expect(html).toContain("disabled");
});

it("renders session management, runtime settings, faults, and structured composers", () => {
  vi.stubGlobal("window", {
    location: { origin: "http://localhost:4590", search: "" },
  });
  const model = { ...initialModel, snapshot };
  const views = ["phones", "settings", "faults", "messages"] as const;
  const portal = views
    .map((page) =>
      renderToStaticMarkup(
        createElement(Portal, { model, connected: true, page }),
      ),
    )
    .join("");
  for (const text of [
    "Add business number",
    "Runtime settings",
    "Save runtime settings",
    "Fault rules",
    "Add fault rule",
    "Buttons, lists, locations, and contacts",
    "From and to",
  ])
    expect(portal).toContain(text);
  const simulator = renderToStaticMarkup(
    createElement(Simulator, { model, connected: true }),
  );
  for (const text of [
    "Create user",
    "Rename user",
    "Delete user",
    "Send an attachment as this user",
    "Send a location or contact",
  ])
    expect(simulator).toContain(text);
});
