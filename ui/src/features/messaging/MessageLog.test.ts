import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { expect, it } from "vitest";
import type { Message } from "../../protocol";
import { snapshot } from "../../test/fixtures";
import { MessageLog, messageKind } from "./MessageLog";

const phone = Object.keys(snapshot.data.phone_numbers)[0]!;
const base: Message = {
  id: "wamid.first",
  phone_number_id: phone,
  wa_id: "15550001111",
  direction: "outbound",
  body: "Hello there",
  status: "delivered",
  timestamp: "1700000000",
  error: null,
  callback_data: null,
  reply_to: null,
};
const failed: Message = {
  ...base,
  id: "wamid.second",
  body: "Lost",
  status: "failed",
  timestamp: "1700000100",
  error: {
    code: 131026,
    title: "Message undeliverable",
    message: "Message undeliverable",
    error_data: { details: "Unable to deliver message." },
  },
};

function render(messages: Message[]) {
  return renderToStaticMarkup(
    createElement(MessageLog, {
      state: { ...snapshot, data: { ...snapshot.data, messages } },
    }),
  );
}

it("lists messages newest first with status, number, and error", () => {
  const html = render([base, failed]);
  expect(html.indexOf("wamid.second")).toBeLessThan(
    html.indexOf("wamid.first"),
  );
  expect(html).toContain(
    snapshot.data.phone_numbers[phone]!.display_phone_number,
  );
  expect(html).toContain("+15550001111");
  expect(html).toContain('class="tag status-delivered"');
  expect(html).toContain("(#131026) Message undeliverable");
  expect(html).toContain("Unable to deliver message.");
});

it("names the Cloud API type of each message", () => {
  expect(messageKind(base)).toBe("text");
  expect(
    messageKind({
      ...base,
      rich: { type: "location", data: { latitude: 1, longitude: 2 } },
    }),
  ).toBe("location");
});

it("explains an empty history", () => {
  expect(render([])).toContain("No messages yet.");
});
