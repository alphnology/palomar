import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { expect, it } from "vitest";
import { WebhookFieldTable } from "./WebhookFieldTable";
it("shows versions, subscription state, support limits and accessible actions", () => {
  const html = renderToStaticMarkup(
    createElement(WebhookFieldTable, {
      catalog: [
        {
          name: "messages",
          description: "Message events",
          live: true,
          versions: ["v26.0"],
          scenarios: ["received"],
        },
        {
          name: "account_alerts",
          description: "Account alerts",
          live: false,
          versions: ["v26.0"],
          scenarios: [],
        },
      ],
      filter: "",
      value: (field) => ({
        subscribed: field.name === "messages",
        version: "v26.0",
      }),
      disabled: false,
      edit: () => {},
      test: () => {},
    }),
  );
  expect(html).toContain('aria-label="Version for messages"');
  expect(html).toContain('aria-label="Subscribe to messages" checked=""');
  expect(html).toContain('aria-label="Test account_alerts" disabled=""');
  expect(html).toContain("Not implemented");
  expect(html).toContain("Unsubscribed");
});
