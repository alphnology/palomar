import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { expect, it } from "vitest";
import { CallControl } from "./CallControl";
import { snapshot } from "../../test/fixtures";
import type { Call } from "../../protocol";

const PHONE = "1000000000000201";
const render = (call: Call) => {
  const state = { ...snapshot, data: { ...snapshot.data, calls: [call] } };
  return renderToStaticMarkup(
    createElement(CallControl, {
      state,
      session: snapshot.data.sessions["15551230001"]!,
      phone: snapshot.data.phone_numbers[PHONE],
      disabled: false,
      action: async () => true,
    }),
  );
};
const call = (direction: Call["direction"], state: Call["state"]): Call => ({
  id: "wacid.1",
  phone_number_id: PHONE,
  wa_id: "15551230001",
  direction,
  state,
  created_at: 1_700_000_000,
});

it("lets the user answer or decline a ringing business call", () => {
  const html = render(call("BUSINESS_INITIATED", "ringing"));
  expect(html).toContain("Incoming call…");
  expect(html).toContain("Answer");
  expect(html).toContain("Decline");
});
it("offers hang up for answered calls and calls the user placed", () => {
  for (const html of [
    render(call("BUSINESS_INITIATED", "ongoing")),
    render(call("USER_INITIATED", "ringing")),
  ]) {
    expect(html).toContain("Hang up");
    expect(html).not.toContain("Answer");
  }
});
