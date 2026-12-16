import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { expect, it } from "vitest";
import {
  TemplatePanel,
  templateComponents,
  templatePreview,
} from "./TemplatePanel";
import { CallbackSettings } from "../webhooks/CallbackSettings";
import { fields } from "./form";
import { snapshot } from "../../test/fixtures";
import { applyEvent, initialModel, parseEvent } from "../../protocol";
import type { Template } from "../../protocol";

const template: Template = {
  waba_id: "1000000000000101",
  id: "2000000000000001",
  name: "hello_world",
  language: "en_US",
  category: "UTILITY",
  parameter_format: "POSITIONAL",
  status: "PENDING",
  rejected_reason: null,
  components: [
    {
      type: "BODY",
      text: "Hi {{1}}, order {{2}}.",
      example: {
        body_text: [
          ["<Ana>", "42"],
          ["Ben", "43"],
        ],
      },
    },
  ],
};
it("reconciles template creation, review, deletion, and reset without duplicates", () => {
  let model = applyEvent(initialModel, {
    id: 1,
    type: "snapshot",
    data: { state: snapshot, missed_events: 0 },
  });
  const changed = parseEvent(
    JSON.stringify({ id: 2, type: "template_changed", data: template }),
  );
  model = applyEvent(model, changed);
  model = applyEvent(
    model,
    parseEvent(
      JSON.stringify({
        id: 3,
        type: "template_changed",
        data: { ...template, status: "APPROVED" },
      }),
    ),
  );
  expect(Object.keys(model.snapshot!.data.templates)).toHaveLength(1);
  expect(model.snapshot?.data.templates[template.id]?.status).toBe("APPROVED");
  model = applyEvent(
    model,
    parseEvent(
      JSON.stringify({ id: 4, type: "template_deleted", data: template.id }),
    ),
  );
  expect(model.snapshot?.data.templates).toEqual({});
  model = applyEvent(model, { ...changed, id: 5 });
  model = applyEvent(model, { id: 6, type: "state_reset", data: snapshot });
  expect(model.snapshot?.data.templates).toEqual({});
});

it("rejects unsupported template wire shapes", () => {
  for (const bad of [
    { status: "UNKNOWN" },
    { category: "AUTHENTICATION" },
    { authentication: { add_security_recommendation: true } },
    { components: [{ type: "BODY", text: 1 }] },
    { components: [{ type: "HEADER", format: "IMAGE", text: "x" }] },
    { components: [{ type: "BODY", text: "x", example: { body_text: [1] } }] },
  ]) {
    expect(() =>
      parseEvent(
        JSON.stringify({
          id: 1,
          type: "template_changed",
          data: { ...template, ...bad },
        }),
      ),
    ).toThrow();
  }
});

it("builds Paloma-compatible numbered examples and preserves unchanged sample rows", () => {
  const fields = {
    parameterFormat: "POSITIONAL" as const,
    header: "Hello {{1}}",
    headerExample: "Ana",
    body: "Hi {{1}}, order {{2}}.",
    bodyExamples: "<Ana>\n42",
    footer: "Thank you",
  };
  const components = templateComponents(fields, template.components);
  expect(components[0]).toEqual({
    type: "HEADER",
    format: "TEXT",
    text: "Hello {{1}}",
    example: { header_text: ["Ana"] },
  });
  expect(components[1]).toEqual(template.components[0]);
  expect(
    templateComponents(
      { ...fields, bodyExamples: "Maria\n123" },
      template.components,
    )[1],
  ).toEqual({
    type: "BODY",
    text: fields.body,
    example: { body_text: [["Maria", "123"]] },
  });
  expect(templatePreview("{{1}} + {{2}} + {{1}}", ["$&", "<b>"])).toBe(
    "$& + <b> + $&",
  );
  expect(templatePreview("Hello {{2}}", [])).toBe("Hello {{2}}");
});

it("renders escaped previews and disables template mutations offline", () => {
  const state = {
    ...snapshot,
    data: { ...snapshot.data, templates: { [template.id]: template } },
  };
  const html = renderToStaticMarkup(
    createElement(TemplatePanel, { state, connected: false }),
  );
  for (const text of [
    "Message templates",
    "Create a template",
    "hello_world",
    "PENDING",
    "Submit edit for review",
    "Approve",
    "Reject",
    "Pause",
    "Disable",
    "Delete this language",
    "disabled",
  ])
    expect(html).toContain(text);
  expect(html).toContain("Hi &lt;Ana&gt;, order 42.");
  expect(html).not.toContain("dangerouslySetInnerHTML");
});

it("keeps callback configuration separate from field subscriptions", () => {
  const html = renderToStaticMarkup(
    createElement(CallbackSettings, { state: snapshot, connected: true }),
  );
  expect(html).toContain("Webhook callbacks");
  expect(html).not.toContain("Subscribe to template status updates");
});

it("builds Meta's named examples in variable order and previews by name", () => {
  const components = templateComponents({
    parameterFormat: "NAMED",
    header: "Hi {{first_name}}",
    headerExample: "Pablo",
    body: "Thank you, {{first_name}}! Order {{order_number}}. {{first_name}}",
    bodyExamples: "Pablo\n860198-230332",
    footer: "",
  });
  expect(components).toEqual([
    {
      type: "HEADER",
      format: "TEXT",
      text: "Hi {{first_name}}",
      example: {
        header_text_named_params: [
          { param_name: "first_name", example: "Pablo" },
        ],
      },
    },
    {
      type: "BODY",
      text: "Thank you, {{first_name}}! Order {{order_number}}. {{first_name}}",
      example: {
        body_text_named_params: [
          { param_name: "first_name", example: "Pablo" },
          { param_name: "order_number", example: "860198-230332" },
        ],
      },
    },
  ]);
  expect(
    templatePreview(
      "{{order_number}} for {{first_name}} {{1}}",
      ["$&", "<b>"],
      "NAMED",
    ),
  ).toBe("$& for <b> {{1}}");
  // Stored named examples load back in the order the editor shows them.
  const stored = {
    ...template,
    parameter_format: "NAMED" as const,
    components: [
      {
        type: "BODY" as const,
        text: "{{a}} then {{b}}",
        example: {
          body_text_named_params: [
            { param_name: "b", example: "second" },
            { param_name: "a", example: "first" },
          ],
        },
      },
    ],
  };
  expect(fields(stored).bodyExamples).toBe("first\nsecond");
  expect(fields(stored).parameterFormat).toBe("NAMED");
});
