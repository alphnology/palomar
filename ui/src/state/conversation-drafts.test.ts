import { expect, it } from "vitest";
import { createDraftStore } from "./conversation-drafts";
it("isolates drafts and quoted targets by phone/user and keeps delayed writes on the original conversation", () => {
  const store = createDraftStore();
  store.set("phone-a:user", {
    body: "Alpha",
    reply: { phone: "phone-a", id: "a" },
  });
  store.set("phone-b:user", { body: "Beta", reply: null });
  store.set("phone-a:user", { body: "", reply: null });
  expect(store.get("phone-b:user")?.body).toBe("Beta");
});
it("bounds retention and removes drafts for deleted users or phones", () => {
  const store = createDraftStore();
  for (let i = 0; i < 129; i++)
    store.set(`phone:user${i}`, { body: "draft", reply: null });
  expect(store.get("phone:user0")).toBeUndefined();
  expect(store.get("phone:user128")?.body).toBe("draft");
  store.prune(new Set(["phone"]), new Set(["user128"]));
  expect(store.get("phone:user127")).toBeUndefined();
  expect(store.get("phone:user128")).toBeDefined();
  store.prune(new Set(), new Set(["user128"]));
  expect(store.get("phone:user128")).toBeUndefined();
});

it("does not clear text entered after an older send request began", () => {
  const store = createDraftStore();
  const submitted = { body: "Sent draft", reply: null };
  store.set("phone:user", submitted);
  store.set("phone:user", { body: "New unsent draft", reply: null });
  expect(store.clearIfCurrent("phone:user", submitted)).toBe(false);
  expect(store.get("phone:user")?.body).toBe("New unsent draft");
  const current = store.get("phone:user");
  expect(store.clearIfCurrent("phone:user", current)).toBe(true);
  expect(store.get("phone:user")?.body).toBe("");
});
