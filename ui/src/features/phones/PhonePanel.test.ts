import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { expect, it } from "vitest";
import { PhonePanel } from "./PhonePanel";
import { snapshot } from "../../test/fixtures";
import { applyEvent, initialModel, parseEvent } from "../../protocol";

const id = "1000000000000201";
it("applies phone lifecycle and profile events and restores seeded state on reset", () => {
  let model = applyEvent(initialModel, {
    id: 1,
    type: "snapshot",
    data: { state: snapshot, missed_events: 0 },
  });
  const changed = {
    ...snapshot.data.phone_settings[id]!,
    registration: "deregistered",
    two_step_enabled: true,
    phone_number_id: id,
  };
  model = applyEvent(
    model,
    parseEvent(JSON.stringify({ id: 2, type: "phone_changed", data: changed })),
  );
  expect(model.snapshot?.data.phone_settings[id]?.registration).toBe(
    "deregistered",
  );
  expect(model.snapshot?.data.phone_settings[id]?.two_step_enabled).toBe(true);
  expect(model.snapshot?.data.phone_settings[id]?.profile).toEqual(
    snapshot.data.phone_settings[id]?.profile,
  );
  expect(model.snapshot?.data.phone_settings[id]).not.toHaveProperty(
    "phone_number_id",
  );
  model = applyEvent(model, { id: 3, type: "state_reset", data: snapshot });
  expect(model.snapshot?.data.phone_settings[id]?.registration).toBe(
    "registered",
  );
  expect(model.snapshot?.data.phone_settings[id]?.two_step_enabled).toBe(false);
});

it("rejects malformed phone states and accepts verification deadlines", () => {
  const changed = {
    ...snapshot.data.phone_settings[id]!,
    phone_number_id: id,
    verification: { status: "code_requested", expires_at: 123 },
  };
  const event = { id: 1, type: "phone_changed", data: changed };
  expect(parseEvent(JSON.stringify(event)).type).toBe("phone_changed");
  for (const bad of [
    { registration: "unknown" },
    { verification: { status: "code_requested", expires_at: -1 } },
    { profile: {} },
    { two_step_enabled: "true" },
    { phone_number_id: null },
  ]) {
    expect(() =>
      parseEvent(JSON.stringify({ ...event, data: { ...changed, ...bad } })),
    ).toThrow();
  }
});

it("renders phone and profile controls while keeping actions disabled offline", () => {
  const state = {
    ...snapshot,
    data: {
      ...snapshot.data,
      phone_numbers: {
        [id]: {
          ...snapshot.data.phone_numbers[id]!,
          verified_name: "<Example>",
        },
      },
    },
  };
  const html = renderToStaticMarkup(
    createElement(PhonePanel, { state, connected: false }),
  );
  for (const label of [
    "Business numbers",
    "Register number",
    "Deregister number",
    "Six-digit PIN",
    "Set two-step PIN",
    "Request verification code",
    "Verify code",
    "Edit business profile",
    "Save profile",
    "Discard edits",
  ])
    expect(html).toContain(label);
  expect(html).toContain("&lt;Example&gt;");
  expect(html).toContain('type="password"');
  expect(html).toContain('autoComplete="new-password"');
  expect(html).toContain("disabled");
  expect(html).not.toContain('value="739281"');
});
