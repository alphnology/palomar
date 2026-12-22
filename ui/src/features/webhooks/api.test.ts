import { readFileSync } from "node:fs";
import { expect, it } from "vitest";
import { fieldCatalog, testPreview } from "./api";
it("accepts the Rust catalog and distinguishes available tests from unimplemented fields", () => {
  const value: unknown = JSON.parse(
    readFileSync(
      new URL(
        "../../../../tests/fixtures/webhook-fields.json",
        import.meta.url,
      ),
      "utf8",
    ),
  );
  const fields = fieldCatalog(value);
  expect(fields.find((field) => field.name === "messages")?.scenarios).toEqual([
    "received",
    "sent",
    "delivered",
    "read",
    "failed",
    "call_permission_reply",
    "user_changed_number",
    "user_changed_user_id",
  ]);
  expect(
    fields.find((field) => field.name === "account_alerts")?.scenarios,
  ).toEqual(["capabilities_deferred"]);
  expect(
    fields.find((field) => field.name === "phone_number_quality_update"),
  ).toMatchObject({
    requires_phone: true,
    live: false,
    scenarios: ["onboarding", "throughput_upgrade"],
  });
  expect(fields.find((field) => field.name === "account_update")).toMatchObject(
    { requires_phone: false, live: false },
  );
  expect(
    fields.find((field) => field.name === "user_preferences"),
  ).toMatchObject({
    requires_phone: true,
    live: false,
    scenarios: ["stop", "resume"],
  });
  expect(
    fields.find((field) => field.name === "smb_message_echoes"),
  ).toMatchObject({
    requires_phone: true,
    live: false,
    scenarios: ["text", "text_private", "revoke"],
  });
  expect(
    fields.find((field) => field.name === "smb_app_state_sync"),
  ).toMatchObject({
    requires_phone: true,
    live: false,
    scenarios: ["add", "remove", "add_private", "remove_private"],
  });
  expect(fields.find((field) => field.name === "history")).toMatchObject({
    requires_phone: true,
    live: false,
    scenarios: ["thread", "thread_private", "declined"],
  });
  expect(
    fields.find((field) => field.name === "account_review_update"),
  ).toMatchObject({
    requires_phone: false,
    live: false,
    scenarios: ["approved", "rejected", "pending", "deferred"],
  });
  expect(fields.find((field) => field.name === "account_alerts")).toMatchObject(
    {
      requires_phone: false,
      live: false,
      scenarios: ["capabilities_deferred"],
    },
  );
  expect(
    fields.find((field) => field.name === "message_template_quality_update"),
  ).toMatchObject({
    requires_phone: false,
    live: false,
    scenarios: ["green_to_yellow"],
  });
  expect(
    fields.find((field) => field.name === "template_category_update"),
  ).toMatchObject({
    requires_phone: false,
    live: false,
    scenarios: ["impending", "changed"],
  });
  expect(
    fields.find((field) => field.name === "message_template_components_update"),
  ).toMatchObject({
    requires_phone: false,
    live: false,
    scenarios: ["body_only", "with_buttons"],
  });
  expect(fields.every((field) => field.versions.includes("v26.0"))).toBe(true);
  expect(() =>
    fieldCatalog({ data: [{ name: "messages", versions: [] }] }),
  ).toThrow("Invalid webhook field catalog");
});
it("validates preview responses before offering delivery", () => {
  expect(
    testPreview({ body: "{}", endpoint: null, subscribed: false }).endpoint,
  ).toBeNull();
  expect(() =>
    testPreview({
      body: {},
      endpoint: "http://receiver.test",
      subscribed: true,
    }),
  ).toThrow("Invalid webhook preview");
});
