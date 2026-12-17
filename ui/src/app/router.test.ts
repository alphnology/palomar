import { expect, it } from "vitest";
import { portalHref, routeFor, userChatHref } from "./router";
it("keeps WABA identity in routes and preserves it through instance pages", () => {
  const id = "2000000000000001";
  expect(routeFor(portalHref(id, "templates"))).toEqual({
    surface: "portal",
    page: "templates",
    waba: id,
    invalid: false,
  });
  expect(routeFor(portalHref(id, "settings"))).toMatchObject({
    page: "settings",
    waba: id,
    invalid: false,
  });
  expect(routeFor("/simulator?waba=" + id)).toMatchObject({
    surface: "simulator",
    waba: id,
    invalid: false,
  });
});
it("rejects malformed paths and IDs rather than selecting a different account", () => {
  for (const path of [
    "/other",
    "/portal/wabas/abc/overview",
    "/portal/wabas/%2F/phones",
    "/portal/wabas/%/templates",
    "/portal/wabas/123/unknown",
  ])
    expect(routeFor(path).invalid).toBe(true);
  expect(routeFor("/portal/wabas/123/templates").waba).toBe("123");
});
it("opens an account overview when the account URL has no page", () => {
  for (const path of [
    "/portal/wabas/2000000000000001",
    "/portal/wabas/2000000000000001/",
  ])
    expect(routeFor(path)).toEqual({
      surface: "portal",
      page: "overview",
      waba: "2000000000000001",
      invalid: false,
    });
  expect(routeFor("/portal/wabas/abc").invalid).toBe(true);
  expect(routeFor("/portal/wabas").invalid).toBe(true);
});

it("opens one user's chat with an optional account, chat, and pinned view", () => {
  expect(
    routeFor(
      "/simulator/users/15551230001?waba=1000000000000101&phone=1000000000000201&view=mobile",
    ),
  ).toEqual({
    surface: "user",
    page: "overview",
    user: "15551230001",
    waba: "1000000000000101",
    phone: "1000000000000201",
    view: "mobile",
    invalid: false,
  });
  // No account lets the chat choose; an unknown view follows the screen.
  expect(routeFor("/simulator/users/15551230001?view=tv")).toEqual({
    surface: "user",
    page: "overview",
    user: "15551230001",
    waba: "",
    invalid: false,
  });
  for (const path of [
    "/simulator/users/ana",
    "/simulator/users/1234",
    "/simulator/users/15551230001?waba=abc",
    "/simulator/users/%",
    "/simulator/users/15551230001/extra",
  ])
    expect(routeFor(path).invalid, path).toBe(true);
  expect(
    userChatHref("15551230001", { waba: "1000000000000101", view: "web" }),
  ).toBe("/simulator/users/15551230001?waba=1000000000000101&view=web");
  expect(userChatHref("15551230001")).toBe("/simulator/users/15551230001");
});

it("keeps a QR preview in standalone chat links", () => {
  const qr = "qr.palomar.000000000000002a";
  const path = userChatHref("15551230001", {
    waba: "1000000000000101",
    phone: "1000000000000201",
    view: "mobile",
    qr,
  });
  expect(routeFor(path)).toMatchObject({
    surface: "user",
    waba: "1000000000000101",
    phone: "1000000000000201",
    view: "mobile",
    qr,
    invalid: false,
  });
});

it("opens a Flow preview link on its own surface", () => {
  const token = "0123456789abcdef0123456789abcdef";
  expect(
    routeFor(`/portal/flows/1000000000000901/preview?token=${token}`),
  ).toMatchObject({
    surface: "flow-preview",
    flow: "1000000000000901",
    token,
    invalid: false,
  });
  expect(
    routeFor("/portal/flows/1000000000000901/preview?token=nope"),
  ).toMatchObject({ surface: "flow-preview", invalid: true });
  expect(routeFor("/portal/flows/abc/preview")).toMatchObject({
    surface: "portal",
    invalid: true,
  });
});
