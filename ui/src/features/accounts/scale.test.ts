import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { expect, it } from "vitest";
import { AccountsPage } from "./AccountsPage";
import { ConversationList } from "../messaging/ChatChrome";
import { scaledSnapshot } from "../../test/fixtures";
import type { Message } from "../../protocol";

const large = scaledSnapshot(60);

it("shows accounts and businesses a page at a time", () => {
  const html = renderToStaticMarkup(
    createElement(AccountsPage, { state: large, connected: true }),
  );
  // 61 WABAs and 61 businesses, each a table: a header and the first 50 rows.
  expect(html.match(/<tr>/g)?.length).toBe(2 * (1 + 50));
  // Names sort as people read them, so Seed WABA 002 comes before 010.
  expect(html.indexOf("Seed WABA 002")).toBeLessThan(
    html.indexOf("Seed WABA 010"),
  );
  expect(html).toContain("Showing 50 of 61 WABAs");
  expect(html).toContain("Showing 50 of 61 businesses");
  expect(html).toContain("Show 11 more");
  expect(html).toContain("Filter businesses");
});

it("lists recent chats first and offers search for many numbers", () => {
  const message = (id: string, phone: string): Message => ({
    id,
    phone_number_id: phone,
    wa_id: "15551230001",
    direction: "inbound",
    body: `Hello from ${id}`,
    status: "delivered",
    timestamp: "1700000000",
    error: null,
    callback_data: null,
    reply_to: null,
  });
  const state = {
    ...large,
    data: {
      ...large.data,
      messages: [
        message("older", "2000000000002010"),
        message("newer", "2000000000002042"),
      ],
    },
  };
  const html = renderToStaticMarkup(
    createElement(ConversationList, {
      state,
      session: state.data.sessions["15551230001"]!,
      selected: undefined,
      disabled: false,
      choose: () => {},
    }),
  );
  const newer = html.indexOf("Hello from newer");
  const older = html.indexOf("Hello from older");
  const untouched = html.indexOf("Start a conversation");
  expect(newer).toBeGreaterThan(-1);
  expect(newer).toBeLessThan(older);
  expect(older).toBeLessThan(untouched);
  expect(html).toContain("Search chats for Ana");
  expect(html).toContain("Showing 50 of 61 chats");
});
