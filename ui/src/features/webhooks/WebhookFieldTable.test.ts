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
          requires_phone: true,
          versions: ["v26.0"],
          scenarios: ["received"],
        },
        {
          name: "account_alerts",
          description: "Account alerts",
          live: false,
          requires_phone: false,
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
  expect(html).not.toContain("Test account_alerts");
  expect(html).toContain("Show 1 field not supported yet");
});

it("lists unsupported fields when filtered or already subscribed", () => {
  const catalog = [
    {
      name: "messages",
      description: "Message events",
      live: true,
      requires_phone: true,
      versions: ["v26.0"],
      scenarios: ["received"],
    },
    {
      name: "account_alerts",
      description: "Account alerts",
      live: false,
      requires_phone: false,
      versions: ["v26.0"],
      scenarios: [],
    },
  ];
  const render = (filter: string, subscribed: string[]) =>
    renderToStaticMarkup(
      createElement(WebhookFieldTable, {
        catalog,
        filter,
        value: (field) => ({
          subscribed: subscribed.includes(field.name),
          version: "v26.0",
        }),
        disabled: false,
        edit: () => {},
        test: () => {},
      }),
    );
  const filtered = render("alerts", []);
  expect(filtered).toContain('aria-label="Test account_alerts" disabled=""');
  expect(filtered).toContain("Not supported yet");
  expect(filtered).not.toMatch(/Show \d+ fields? not supported yet/);
  const subscribed = render("", ["account_alerts"]);
  expect(subscribed).toContain('aria-label="Subscribe to account_alerts"');
  expect(subscribed).not.toMatch(/Show \d+ fields? not supported yet/);
});
