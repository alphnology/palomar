import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, expect, it, vi } from "vitest";
import { PhoneContacts } from "./PhoneContacts";
import { Simulator } from "../../app";
import { snapshot } from "../../test/fixtures";
import { applyEvent, initialModel, parseEvent } from "../../protocol";

afterEach(() => vi.unstubAllGlobals());
const id = "1000000000000201";
const code = {
  code: "qr.palomar.1",
  phone_number_id: id,
  prefilled_message: "Hello <script> 🕊",
  deep_link_url: "http://127.0.0.1:4590/simulator?qr=qr.palomar.1",
};

it("reconciles block lists and QR records from live changes and reset", () => {
  let model = applyEvent(initialModel, {
    id: 1,
    type: "snapshot",
    data: { state: snapshot, missed_events: 0 },
  });
  model = applyEvent(
    model,
    parseEvent(
      JSON.stringify({
        id: 2,
        type: "blocklist_changed",
        data: { phone_number_id: id, users: ["15551230001"] },
      }),
    ),
  );
  expect(model.snapshot?.data.blocked_users[id]).toEqual(["15551230001"]);
  model = applyEvent(
    model,
    parseEvent(JSON.stringify({ id: 3, type: "qr_changed", data: code })),
  );
  model = applyEvent(
    model,
    parseEvent(
      JSON.stringify({
        id: 4,
        type: "qr_changed",
        data: { ...code, prefilled_message: "Changed" },
      }),
    ),
  );
  expect(Object.keys(model.snapshot!.data.qr_codes)).toHaveLength(1);
  expect(model.snapshot?.data.qr_codes[code.code]?.prefilled_message).toBe(
    "Changed",
  );
  model = applyEvent(
    model,
    parseEvent(JSON.stringify({ id: 5, type: "qr_deleted", data: code.code })),
  );
  expect(model.snapshot?.data.qr_codes).toEqual({});
  model = applyEvent(model, { id: 6, type: "state_reset", data: snapshot });
  expect(model.snapshot?.data.blocked_users[id]).toEqual([]);
  expect(() =>
    parseEvent(
      JSON.stringify({
        id: 7,
        type: "blocklist_changed",
        data: { phone_number_id: id, users: [1] },
      }),
    ),
  ).toThrow();
  expect(() =>
    parseEvent(
      JSON.stringify({
        id: 8,
        type: "qr_changed",
        data: { ...code, deep_link_url: null },
      }),
    ),
  ).toThrow();
});

it("renders safe preview links, escaped messages, and disabled mutation controls", () => {
  const html = renderToStaticMarkup(
    createElement(PhoneContacts, {
      users: ["15551230001"],
      codes: [code],
      disabled: true,
      run: async () => true,
    }),
  );
  for (const text of [
    "Blocked users (1)",
    "Unblock",
    "QR preview links (1)",
    "Update message",
    "Delete link",
    "Preview in simulator",
    "disabled",
  ])
    expect(html).toContain(text);
  expect(html).toContain("Hello &lt;script&gt;");
  expect(html).toContain('href="/simulator?qr=qr.palomar.1"');
  expect(html).not.toContain('src="');
});

it("prefills simulator messages through a local QR record without sending them", () => {
  vi.stubGlobal("window", { location: { search: "?qr=qr.palomar.1" } });
  const state = {
    ...snapshot,
    data: {
      ...snapshot.data,
      qr_codes: { [code.code]: code },
      blocked_users: { [id]: ["15551230001"] },
    },
  };
  const html = renderToStaticMarkup(
    createElement(Simulator, {
      model: { ...initialModel, snapshot: state },
      connected: true,
    }),
  );
  expect(html).toContain("Local QR preview");
  expect(html).toContain("Hello &lt;script&gt;");
  expect(html).toContain("Blocked by this business number");
  vi.stubGlobal("window", { location: { search: "?qr=deleted" } });
  const deleted = renderToStaticMarkup(
    createElement(Simulator, {
      model: { ...initialModel, snapshot },
      connected: true,
    }),
  );
  expect(deleted).toContain("This QR preview link is unavailable");
  expect(deleted).not.toContain("Hello &lt;script&gt;");
});
