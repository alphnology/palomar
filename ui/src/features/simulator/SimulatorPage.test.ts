import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { expect, it } from "vitest";
import { Simulator, matchesSession } from "./SimulatorPage";
import { initialModel } from "../../state/model";
import { snapshot } from "../../test/fixtures";

const withUsers = (count: number) => ({
  ...initialModel,
  snapshot: {
    ...snapshot,
    data: {
      ...snapshot.data,
      sessions: Object.fromEntries(
        Array.from({ length: count }, (_, index) => {
          const wa_id = `1555030${String(index).padStart(4, "0")}`;
          return [wa_id, { wa_id, name: `Contact ${index}`, online: true }];
        }),
      ),
    },
  },
});
const phones = (html: string) =>
  (html.match(/<article[^>]*simulated phone/g) ?? []).length;

it("shows a few users side by side and focuses the first of many", () => {
  const few = renderToStaticMarkup(
    createElement(Simulator, { model: withUsers(2), connected: true }),
  );
  expect(phones(few)).toBe(2);
  expect(few).not.toContain("Search name or number");
  const many = renderToStaticMarkup(
    createElement(Simulator, { model: withUsers(10), connected: true }),
  );
  expect(phones(many)).toBe(1);
  expect(many).toContain("Contact 0&#x27;s simulated phone");
  expect(many).toContain("Search name or number");
  expect(many).not.toContain("Close attachment preview");
});

it("matches users by name, and by digits only for number-like queries", () => {
  const user = { name: "Contact 12", wa_id: "15551230003" };
  expect(matchesSession(user, "")).toBe(true);
  expect(matchesSession(user, "contact")).toBe(true);
  expect(matchesSession(user, "+1 555-123")).toBe(true);
  // "contact 3" must not match every number that contains a 3.
  expect(matchesSession({ ...user, name: "Ana" }, "contact 3")).toBe(false);
  expect(matchesSession(user, "999")).toBe(false);
});
