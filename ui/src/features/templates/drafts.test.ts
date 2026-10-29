import { expect, it } from "vitest";
import { createTemplateDraftStore } from "./drafts";
import { empty } from "./form";
it("keeps template form drafts isolated by WABA and resource across navigation", () => {
  const store = createTemplateDraftStore();
  store.set("a:new", { ...empty, body: "Alpha" });
  store.set("b:new", { ...empty, body: "Beta" });
  store.set("a:new", null);
  expect(store.get("b:new")?.body).toBe("Beta");
  store.set("a:template-a", { ...empty, body: "Edited A" });
  store.prune(new Set(["a", "b"]), new Set());
  expect(store.get("a:template-a")).toBeNull();
  expect(store.get("b:new")?.body).toBe("Beta");
  store.prune(new Set(["a"]), new Set());
  expect(store.get("b:new")).toBeNull();
});

it("keeps newer edits when an earlier submission completes after navigation", () => {
  const store = createTemplateDraftStore();
  const submitted = { ...empty, body: "Submitted" };
  store.set("a:new", submitted);
  store.set("a:new", { ...empty, body: "New edit" });
  expect(store.clearIfCurrent("a:new", submitted)).toBe(false);
  expect(store.get("a:new")?.body).toBe("New edit");
});
