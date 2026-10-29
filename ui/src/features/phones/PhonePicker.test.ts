import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { expect, it } from "vitest";
import { PHONE_CARD_LIMIT, PhonePicker, resolvePhone } from "./PhonePicker";

const phone = (index: number) => ({
  waba_id: "1000000000000101",
  id: `100000000000020${index}`,
  display_phone_number: `+1 555-010-000${index}`,
  verified_name: `Business ${index}`,
});
const render = (count: number, value?: string) =>
  renderToStaticMarkup(
    createElement(PhonePicker, {
      label: "Sending number",
      phones: Array.from({ length: count }, (_, index) => phone(index)),
      value,
      onChange: () => undefined,
    }),
  );

it("shows a single business number as text instead of a control", () => {
  const html = render(1, phone(0).id);
  expect(html).toContain('aria-label="Sending number"');
  expect(html).toContain("Business 0");
  expect(html).toContain("+1 555-010-0000");
  expect(html).not.toContain("<select");
  expect(html).not.toContain('type="radio"');
  expect(render(0)).toContain("No business numbers");
});

it("uses cards for a few numbers and a select beyond the card limit", () => {
  const cards = render(3, phone(1).id);
  expect(cards.match(/type="radio"/g)).toHaveLength(3);
  expect(cards).toContain(`checked="" value="${phone(1).id}"`);
  const many = render(PHONE_CARD_LIMIT + 1);
  expect(many).toContain("<select");
  expect(many).toContain("Business 5 · +1 555-010-0005");
});

it("requires an explicit choice when the selected number disappears", () => {
  const phones = { [phone(0).id]: phone(0) };
  expect(resolvePhone(phones, null)?.id).toBe(phone(0).id);
  expect(resolvePhone(phones, phone(1).id)).toBeUndefined();
  expect(resolvePhone(phones, null, phone(1).id)).toBeUndefined();
  const html = render(1, phone(1).id);
  expect(html).toContain('type="radio"');
  expect(html).not.toContain('checked=""');
  expect(html).toContain("The selected business number is unavailable");
});
