import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { expect, it } from "vitest";
import { PhonePanel } from "./PhonePanel";
import { OverviewPage } from "../overview/OverviewPage";
import { initialModel } from "../../state/model";
import { scaledSnapshot, snapshot } from "../../test/fixtures";

/** The seed WABA holding the seed number plus `extra` more. */
function busyWaba(extra: number) {
  const large = scaledSnapshot(extra);
  for (const phone of Object.values(large.data.phone_numbers))
    phone.waba_id = "1000000000000101";
  return large;
}

it("keeps full cards for a few numbers and a table for many", () => {
  const few = renderToStaticMarkup(
    createElement(PhonePanel, { state: snapshot, connected: true }),
  );
  expect(few).toContain("Register number");
  expect(few).not.toContain("Filter business numbers");
  const many = renderToStaticMarkup(
    createElement(PhonePanel, { state: busyWaba(60), connected: true }),
  );
  expect(many).toContain("Filter business numbers");
  // Rows only: no card is open until Manage is chosen.
  expect(many).not.toContain("Register number");
  expect(many.match(/aria-expanded="false"/g)?.length).toBe(50);
  expect(many).toContain("Showing 50 of 61 numbers");
});

it("summarizes many numbers on the overview", () => {
  const html = renderToStaticMarkup(
    createElement(OverviewPage, {
      model: { ...initialModel, snapshot: busyWaba(60) },
    }),
  );
  expect(html.match(/class="label">Phone number ID · /g)?.length).toBe(3);
  expect(html).toContain("View all 61 phone number IDs");
  expect(html).toContain("Showing 10 of 61 numbers");
  expect(html).toContain("Search and manage all 61 numbers");
});
