import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { expect, it } from "vitest";
import { AccountsPage } from "./AccountsPage";
import { WabaFinder, FINDER_THRESHOLD } from "../../app/WabaFinder";
import { snapshot } from "../../test/fixtures";

const many = (count: number) => {
  const base = snapshot.data.wabas["1000000000000101"]!;
  const wabas = { ...snapshot.data.wabas };
  for (let index = 0; index < count; index++) {
    const id = `20000000000000${String(index).padStart(2, "0")}`;
    wabas[id] = { ...base, id, name: `Store ${index}` };
  }
  return { ...snapshot, data: { ...snapshot.data, wabas } };
};

it("lists each WABA once in a searchable table with business counts", () => {
  const html = renderToStaticMarkup(
    createElement(AccountsPage, { state: many(3), connected: true }),
  );
  expect(html).toContain("Filter WABAs");
  expect(html.match(/>Store 1</g)).toHaveLength(1);
  expect(html).toContain("4 WABAs");
  expect(html).toContain('aria-label="Manage Store 1"');
});

it("offers a WABA finder only for long lists", () => {
  const short = renderToStaticMarkup(
    createElement(WabaFinder, { data: many(2).data, page: "overview" }),
  );
  expect(short).toBe("");
  const long = renderToStaticMarkup(
    createElement(WabaFinder, {
      data: many(FINDER_THRESHOLD).data,
      page: "overview",
    }),
  );
  expect(long).toContain('aria-label="Find a WABA"');
  expect(long).toContain("Store 7");
});
