import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { expect, it } from "vitest";
import { BusinessHeader, ConversationList, messageDate } from "./ChatChrome";
import { snapshot } from "../../test/fixtures";
import type { Message } from "../../lib/protocol";
it("identifies the business inside the conversation and keeps the user in navigation labels", () => {
  const html = renderToStaticMarkup(
    createElement(BusinessHeader, {
      phone: {
        id: "p",
        waba_id: "w",
        verified_name: "Store <North>",
        display_phone_number: "+15550100001",
      },
      user: "Ana",
      openChats: () => {},
    }),
  );
  expect(html).toContain("Store &lt;North&gt;");
  expect(html).toContain("+15550100001");
  expect(html).toContain("Open chats for Ana");
  expect(html).not.toContain("typing");
});
it.each(["delivered", "played"] as const)(
  "chat previews show %s messages only for their user and business",
  (status) => {
    const base: Message = {
      id: "m1",
      wa_id: "15551230001",
      phone_number_id: "1000000000000201",
      direction: "outbound",
      body: "Delivered preview",
      status,
      timestamp: "1700000000",
      error: null,
      callback_data: null,
      reply_to: null,
    };
    const state = {
      ...snapshot,
      data: {
        ...snapshot.data,
        messages: [
          base,
          {
            ...base,
            id: "m2",
            body: "Pending business message",
            status: "accepted" as const,
          },
          {
            ...base,
            id: "m3",
            wa_id: "15551230002",
            body: "Other user's private message",
          },
        ],
      },
    };
    const html = renderToStaticMarkup(
      createElement(ConversationList, {
        state,
        session: snapshot.data.sessions["15551230001"]!,
        selected: base.phone_number_id,
        disabled: false,
        choose: () => {},
      }),
    );
    expect(html).toContain("Delivered preview");
    expect(html).not.toContain("Pending business message");
    expect(html).not.toContain("Other user&#x27;s private message");
  },
);
it("uses real Unix timestamps and rejects malformed or out-of-range dates", () => {
  expect(messageDate("1700000000")?.toISOString()).toBe(
    "2023-11-14T22:13:20.000Z",
  );
  for (const value of ["", "bad", "Infinity", "9".repeat(100), "-1"])
    expect(messageDate(value)).toBeNull();
});
