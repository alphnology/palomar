import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { expect, it } from "vitest";
import { AutomationEditor, automationRequest } from "./AutomationEditor";
import { snapshot } from "../../test/fixtures";
import { parseEvent } from "../../protocol";

const id = "1000000000000201";

it("saves every part, trimming text and dropping blank ice breakers and slashes", () => {
  expect(
    automationRequest({
      enable_welcome_message: true,
      prompts: [" Plan a trip ", "", "  "],
      commands: [
        { command_name: "/hotel ", command_description: " Book hotel" },
        { command_name: "", command_description: "" },
      ],
    }),
  ).toEqual({
    enable_welcome_message: true,
    prompts: ["Plan a trip"],
    commands: [{ command_name: "hotel", command_description: "Book hotel" }],
  });
});

it("shows the configured ice breakers and commands with Meta's limits", () => {
  const html = renderToStaticMarkup(
    createElement(AutomationEditor, {
      automation: {
        enable_welcome_message: false,
        prompts: ["Plan a trip"],
        commands: [{ command_name: "hotel", command_description: "Book" }],
      },
      disabled: false,
      save: async () => true,
    }),
  );
  expect(html).toContain("1 ice breaker, 1 command");
  expect(html).toContain("Ice breakers (1 of 4)");
  expect(html).toContain("Commands (1 of 30)");
  expect(html).toContain('maxLength="80"');
  expect(html).toContain('maxLength="32"');
  expect(html).toContain('maxLength="256"');
});

it("rejects phone events with malformed conversational automation", () => {
  const changed = { ...snapshot.data.phone_settings[id]!, phone_number_id: id };
  const event = { id: 1, type: "phone_changed", data: changed };
  expect(parseEvent(JSON.stringify(event)).type).toBe("phone_changed");
  for (const bad of [
    undefined,
    { enable_welcome_message: "no", prompts: [], commands: [] },
    { enable_welcome_message: false, prompts: [1], commands: [] },
    {
      enable_welcome_message: false,
      prompts: [],
      commands: [{ command_name: "hotel" }],
    },
  ]) {
    expect(() =>
      parseEvent(
        JSON.stringify({
          ...event,
          data: { ...changed, conversational_automation: bad },
        }),
      ),
    ).toThrow();
  }
});
