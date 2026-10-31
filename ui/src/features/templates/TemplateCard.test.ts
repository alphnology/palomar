import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { expect, it } from "vitest";
import { TemplateCard } from "./TemplateCard";
import { TemplatePanel } from "./TemplatePanel";
import { CallbackSettings } from "../webhooks/CallbackSettings";
import { snapshot } from "../../test/fixtures";
import type { Template } from "../../lib/protocol";

const template: Template = {
  waba_id: "1000000000000101",
  id: "2000000000000001",
  name: "order_update",
  language: "en_US",
  category: "UTILITY",
  parameter_format: "POSITIONAL",
  status: "APPROVED",
  rejected_reason: null,
  components: [
    {
      type: "HEADER",
      format: "TEXT",
      text: "Order {{1}}",
      example: { header_text: ["A-100"] },
    },
    { type: "BODY", text: "Hi {{1}}", example: { body_text: [["Ana"]] } },
    { type: "FOOTER", text: "Palomar Store" },
  ],
};

it("previews the header, body, and footer of a template", () => {
  const html = renderToStaticMarkup(
    createElement(TemplateCard, {
      template,
      waba: template.waba_id,
      disabled: false,
      run: async () => true,
      upload: async () => "4::handle",
    }),
  );
  expect(html).toContain("Order A-100");
  expect(html).toContain("Hi Ana");
  expect(html).toContain("Palomar Store");
});

it("opens the create form only while a WABA has no templates", () => {
  const empty = renderToStaticMarkup(
    createElement(TemplatePanel, { state: snapshot, connected: true }),
  );
  expect(empty).toMatch(
    /<details class="disclosure" open="">\s*<summary>Create a template/,
  );
  const filled = renderToStaticMarkup(
    createElement(TemplatePanel, {
      state: {
        ...snapshot,
        data: { ...snapshot.data, templates: { [template.id]: template } },
      },
      connected: true,
    }),
  );
  expect(filled).not.toMatch(
    /<details class="disclosure" open="">\s*<summary>Create a template/,
  );
});

it("offers clearing a callback only when the scope has one, as a secondary action", () => {
  const none = renderToStaticMarkup(
    createElement(CallbackSettings, { state: snapshot, connected: true }),
  );
  expect(none).not.toContain("Clear app callback");
  const saved = renderToStaticMarkup(
    createElement(CallbackSettings, {
      state: {
        ...snapshot,
        data: {
          ...snapshot.data,
          subscriptions: {
            ...snapshot.data.subscriptions,
            app_callback: "http://127.0.0.1:3000/webhook",
          },
        },
      },
      connected: true,
    }),
  );
  expect(saved).toContain("ui-button--danger");
  expect(saved).toContain("Clear app callback");
  expect(saved).toContain("Verify again checks the saved URL");
  expect(saved).toContain(">Verify again</button>");
});
