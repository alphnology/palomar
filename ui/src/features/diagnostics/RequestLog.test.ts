import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { expect, it } from "vitest";
import { RequestDetails, RequestTable, displayRoute } from "./RequestLog";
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
  expect(displayRoute(failed)).toBe("/{version}/{phone}/messages");
  expect(displayRoute({ ...failed, edge: "message_templates" })).toBe(
    "/{version}/{waba}/message_templates",
  );
  expect(
    displayRoute({ ...failed, edge: undefined, route: "/{version}/{id}" }),
  ).toBe("/{version}/{id}");
  const html = renderToStaticMarkup(
    createElement(RequestTable, {
      model: { ...initialModel, requests: [failed] },
    }),
  );
  expect(html).toContain("/{version}/{phone}/messages");
  expect(html).toContain('aria-expanded="false"');
  expect(html).toContain("(#131026) Message undeliverable");
  expect(html).toContain("Unable to deliver message.");
  expect(html).toContain("Failed requests only");
});

it("extracts returned IDs and names template outcomes", () => {
  expect(resultId({ messages: [{ id: "wamid.1" }] })).toBe("wamid.1");
  expect(resultId({ id: "media.1" })).toBe("media.1");
  expect(resultId({ success: true })).toBeUndefined();
  expect(resultId({ messages: "wamid.1" })).toBeUndefined();
  expect(resultId({ messages: [null], id: 7 })).toBeUndefined();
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
  // The button is named by its action; the value stays out of the accessible name.
  expect(html).toContain(">Copy ID</button>");
  expect(html).not.toContain("aria-label");
});

it("expands a request into its summary, IDs, and Graph error", () => {
  const html = renderToStaticMarkup(
    createElement(RequestDetails, {
      request: { ...failed, waba_id: "101" },
    }),
  );
  expect(html).toContain("POST /{version}/{phone}/messages → 400");
  expect(html).toContain("<code>/{version}/{id}/{edge}</code>");
  expect(html).toContain("<code>palomar-1</code>");
  expect(html).toContain("<code>101</code>");
  expect(html).toContain("&quot;code&quot;: 131026");
  expect(html).toContain("Copy error");
  expect(html).not.toContain("fault rule");
});

it("marks a request a fault rule failed and links to where the rule lives", () => {
  const faulted = {
    ...failed,
    waba_id: "101",
    fault: {
      waba_id: "101",
      id: "2000000000000003",
      message_type: "text" as const,
      recipient: "15551230001",
    },
  };
  const html = renderToStaticMarkup(
    createElement(RequestTable, {
      model: { ...initialModel, requests: [faulted, failed] },
    }),
  );
  expect(html.match(/Failed by fault rule/g)).toHaveLength(1);
  expect(html).toContain(
    "Failed by fault rule: text messages to 15551230001, error 131026.",
  );
  expect(html).toContain('href="/portal/wabas/101/faults"');
  const instance = renderToStaticMarkup(
    createElement(RequestDetails, {
      request: {
        ...faulted,
        fault: { ...faulted.fault, waba_id: null, recipient: null },
      },
    }),
  );
  expect(instance).toContain("text messages to anyone, error 131026");
  expect(instance).toContain('href="/portal/settings?waba=101"');
  expect(instance).toContain("See instance fault rules");
});
