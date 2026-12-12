import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { expect, it } from "vitest";
import { CallControl, describeCall, sessionCall } from "./CallControl";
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

it("describes calls for the activity feed and finds a user's live call", () => {
  expect(describeCall(call("BUSINESS_INITIATED", "ringing"))).toBe(
    "Business called the user · Incoming call…",
  );
  expect(
    describeCall({
      ...call("USER_INITIATED", "ended"),
      start_time: 1_700_000_010,
      end_time: 1_700_000_040,
      end_reason: "user_hung_up",
    }),
  ).toBe("User called the business · ended by the user after 30 s");
  expect(
    describeCall({
      ...call("BUSINESS_INITIATED", "ended"),
      end_reason: "user_declined",
    }),
  ).toBe("Business called the user · declined by the user");
  const state = {
    ...snapshot,
    data: {
      ...snapshot.data,
      calls: [
        call("USER_INITIATED", "ended"),
        call("USER_INITIATED", "ongoing"),
      ],
    },
  };
  expect(sessionCall(state, "15551230001")?.state).toBe("ongoing");
  expect(sessionCall(state, "15551230002")).toBeUndefined();
});
