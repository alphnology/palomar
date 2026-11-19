import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { expect, it } from "vitest";
import { LONG_SELECT_THRESHOLD, LongSelect, matchesOption } from "./LongSelect";

const options = (count: number) =>
  Array.from({ length: count }, (_, i) => ({
    value: `id-${i}`,
    label: `Option ${i}`,
    detail: i % 2 ? "Odd owner" : "Even owner",
  }));
const render = (count: number) =>
  renderToStaticMarkup(
    createElement(LongSelect, {
      "aria-label": "Pick",
      value: "id-1",
      options: options(count),
      onChange: () => {},
    }),
  );

it("stays a native select while the list is short", () => {
  const html = render(LONG_SELECT_THRESHOLD);
  expect(html).toContain("<select");
  expect(html).toContain("Option 1 · Odd owner");
  expect(html).not.toContain('role="combobox"');
});

it("becomes a combobox showing the chosen option when long", () => {
  const html = render(LONG_SELECT_THRESHOLD + 1);
  expect(html).not.toContain("<select");
  expect(html).toContain('role="combobox"');
  expect(html).toContain('aria-expanded="false"');
  expect(html).toContain('value="Option 1 · Odd owner"');
  // The list is not rendered until the field opens.
  expect(html).not.toContain('role="listbox"');
});

it("matches label, detail, and value without case", () => {
  const [even, odd] = options(2);
  expect(matchesOption(odd!, "option 1")).toBe(true);
  expect(matchesOption(odd!, "ODD")).toBe(true);
  expect(matchesOption(even!, "id-0")).toBe(true);
  expect(matchesOption(even!, "odd")).toBe(false);
  expect(matchesOption(even!, "  ")).toBe(true);
});
