import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { expect, test } from "vitest";
import { WhatsAppText } from "./WhatsAppText";

function render(text: string) {
  return renderToStaticMarkup(createElement(WhatsAppText, { text }));
}

test("message text keeps WhatsApp's bold, italic, strike and code", () => {
  expect(render("*Hi* _there_ ~old~ `x = 1`")).toContain(
    "<strong>Hi</strong> <em>there</em> <s>old</s> <code>x = 1</code>",
  );
});

test("markers inside words and around spaces stay as typed", () => {
  const html = render("flow_action_payload, 2*3*4 and * not bold *");
  expect(html).toContain("flow_action_payload, 2*3*4 and * not bold *");
  expect(html).not.toContain("<em>");
  expect(html).not.toContain("<strong>");
});

test("dash lines become a bullet list and the rest stays as lines", () => {
  const html = render("Your answers:\n- rating: good\n- channel: web\nThanks");
  expect(html).toBe(
    '<div class="wa-text"><p>Your answers:</p><ul><li>rating: good</li><li>channel: web</li></ul><p>Thanks</p></div>',
  );
});

test("text is escaped, never parsed as HTML", () => {
  expect(render("<b>hi</b>")).toContain("&lt;b&gt;hi&lt;/b&gt;");
});

test("draws numbered lists and links web addresses like WhatsApp", () => {
  const html = render(
    "Steps:\n3. open\n4. pay at https://shop.test/pay.\nnot a link: shop.test",
  );
  expect(html).toContain(
    '<ol start="3"><li>open</li><li>pay at <a href="https://shop.test/pay"',
  );
  // A sentence's full stop is not part of the link.
  expect(html).toContain(">https://shop.test/pay</a>.</li>");
  expect(html).toContain("not a link: shop.test");
  expect(html).not.toContain('href="shop.test"');
});
