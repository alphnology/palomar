import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { expect, it } from "vitest";
import { RequestTable, displayRoute } from "./RequestLog";
import { initialModel } from "../../state/model";
import { resultId } from "../../lib/api/messages";
import { templateOutcome } from "../templates/TemplatePanel";
import { ResultNotice } from "../../components/ui/Primitives";

const failed = {
  id: "palomar-1",
  method: "POST",
  route: "/{version}/{id}/{edge}",
  edge: "messages",
  status: 400,
  timestamp: "1700000000",
  error: {
    code: 131026,
    message: "(#131026) Message undeliverable",
    details: "Unable to deliver message.",
  },
};

it("shows readable routes and the Graph error of failed requests", () => {
  expect(displayRoute(failed)).toBe("/{version}/{id}/messages");
  const html = renderToStaticMarkup(
    createElement(RequestTable, {
      model: { ...initialModel, requests: [failed] },
    }),
  );
  expect(html).toContain("/{version}/{id}/messages");
  expect(html).toContain("(#131026) Message undeliverable");
  expect(html).toContain("Unable to deliver message.");
  expect(html).toContain("Failed requests only");
});

it("extracts returned IDs and names template outcomes", () => {
  expect(resultId({ messages: [{ id: "wamid.1" }] })).toBe("wamid.1");
  expect(resultId({ id: "media.1" })).toBe("media.1");
  expect(resultId({ success: true })).toBeUndefined();
  expect(templateOutcome("/v26.0/1/messages", "POST")).toMatch(/accepted/);
  expect(templateOutcome("/v26.0/101/message_templates", "POST")).toMatch(
    /created/,
  );
  expect(templateOutcome("/v26.0/101/message_templates?name=x", "DELETE")).toBe(
    "Template deleted.",
  );
  const html = renderToStaticMarkup(
    createElement(ResultNotice, { text: "Message accepted.", id: "wamid.1" }),
  );
  expect(html).toContain("<code>wamid.1</code>");
  expect(html).toContain('aria-label="Copy ID: wamid.1"');
});
