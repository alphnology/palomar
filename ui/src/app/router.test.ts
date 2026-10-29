import { expect, it } from "vitest";
import { portalHref, routeFor } from "./router";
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
