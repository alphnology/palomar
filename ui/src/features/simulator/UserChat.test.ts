import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { MemoryRouter } from "react-router";
import { expect, it } from "vitest";
import { UserChat } from "./UserChat";
import { ConversationList, chatTime } from "../messaging/ChatChrome";
import { initialModel } from "../../state/model";
import { routeFor } from "../../app/router";
import { scaledSnapshot, snapshot } from "../../test/fixtures";

function render(path: string, state = snapshot) {
  return renderToStaticMarkup(
    createElement(
      MemoryRouter,
      { initialEntries: [path] },
      createElement(UserChat, {
        route: routeFor(path),
        model: { ...initialModel, snapshot: state },
        status: "live",
      }),
    ),
  );
}

it("explains a link to a user who no longer exists", () => {
  const html = render("/simulator/users/15559990000");
  expect(html).toContain("This simulated user isn’t available");
  expect(html).toContain('href="/simulator"');
});

it("does not open a different account when the link's account is unavailable", () => {
  const html = render("/simulator/users/15551230001?waba=999999&view=mobile");
  expect(html).toContain("This account isn’t available");
  expect(html).not.toContain("whatsapp-mobile");
  expect(html).not.toContain("Message from Ana");
});

it("opens the browser view for a known user with a choice of views", () => {
  const html = render("/simulator/users/15551230001?view=web");
  expect(html).toContain("Ana");
  expect(html).toContain('aria-label="Ana&#x27;s WhatsApp"');
  expect(html).toContain("Choose a chat to start");
  expect(html).toContain('aria-pressed="true">Browser');
  const mobile = render("/simulator/users/15551230001?view=mobile");
  expect(mobile).toContain('aria-pressed="true">Mobile');
  expect(mobile).toContain("whatsapp-mobile");
});

it("lists only the account's numbers when the chat list is scoped", () => {
  const large = scaledSnapshot(3);
  const scope = Object.values(large.data.phone_numbers).filter(
    (phone) => phone.waba_id === "2000000000001002",
  );
  const html = renderToStaticMarkup(
    createElement(ConversationList, {
      state: large,
      session: large.data.sessions["15551230001"]!,
      selected: undefined,
      disabled: false,
      choose: () => {},
      scope,
    }),
  );
  expect(html.match(/whatsapp-chat-row/g)?.length).toBe(1);
  expect(html).toContain("Seed WABA 002");
  expect(html).not.toContain("Seed WABA 001");
});

it("shows today's chats by clock and older ones by date", () => {
  const now = new Date(2026, 10, 18, 15, 0);
  const today = String(
    Math.floor(new Date(2026, 10, 18, 9, 5).getTime() / 1000),
  );
  const older = String(
    Math.floor(new Date(2026, 10, 2, 9, 5).getTime() / 1000),
  );
  expect(chatTime(today, now)).toMatch(/09.05/);
  expect(chatTime(older, now)).not.toMatch(/09.05/);
  expect(chatTime("not-a-time", now)).toBe("");
});
