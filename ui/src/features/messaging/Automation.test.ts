import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { expect, it } from "vitest";
import { CommandMenu, IceBreakers, matchingCommands } from "./Automation";

const commands = [
  { command_name: "tickets", command_description: "Book flight tickets" },
  { command_name: "hotel", command_description: "Book hotel" },
];

it("lists commands after a slash and narrows them while the name is typed", () => {
  expect(matchingCommands(commands, "")).toEqual([]);
  expect(matchingCommands(commands, "hello")).toEqual([]);
  expect(matchingCommands(commands, "/")).toEqual(commands);
  expect(matchingCommands(commands, "/HO")).toEqual([commands[1]]);
  expect(matchingCommands(commands, "/hotel Paris")).toEqual([]);
  expect(matchingCommands(commands, "/x")).toEqual([]);
});

it("renders each command with its hint and nothing when none match", () => {
  const html = renderToStaticMarkup(
    createElement(CommandMenu, { commands, draft: "/", choose: () => {} }),
  );
  expect(html).toContain("/tickets");
  expect(html).toContain("Book flight tickets");
  expect(
    renderToStaticMarkup(
      createElement(CommandMenu, { commands, draft: "hi", choose: () => {} }),
    ),
  ).toBe("");
});

it("renders one tappable button per ice breaker", () => {
  const html = renderToStaticMarkup(
    createElement(IceBreakers, {
      prompts: ["Plan a trip", "Find a hotel"],
      disabled: false,
      send: () => {},
    }),
  );
  expect(html.match(/<button/g)).toHaveLength(2);
  expect(html).toContain("Plan a trip");
  expect(
    renderToStaticMarkup(
      createElement(IceBreakers, {
        prompts: [],
        disabled: false,
        send: () => {},
      }),
    ),
  ).toBe("");
});
