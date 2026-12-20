import { expect, test } from "@playwright/test";
import { preparePage, useSnapshot } from "./fixture-app.ts";
import { snapshot } from "../src/test/fixtures.ts";
import type { Template } from "../src/protocol.ts";
test.use({ timezoneId: "UTC" });
const template: Template = {
  waba_id: "1000000000000101",
  id: "booking-portal",
  name: "portal_appointment",
  language: "en_US",
  category: "UTILITY",
  parameter_format: "NAMED",
  status: "APPROVED",
  rejected_reason: null,
  components: [
    { type: "HEADER", format: "TEXT", text: "Your appointment" },
    {
      type: "BODY",
      text: "Hello {{guest}}",
      example: {
        body_text_named_params: [{ param_name: "guest", example: "Ana" }],
      },
    },
    {
      type: "BUTTONS",
      buttons: [
        {
          type: "BOOKING_STATUS",
          booking_url: { url: "https://book.example/{{1}}", example: ["slot"] },
          booking_management_url: {
            url: "https://manage.example/{{1}}",
            example: ["slot"],
          },
          notes: { text: "*Bring ID*\n- [Map](https://example.com/map)" },
        },
      ],
    },
  ],
};
test.beforeEach(async ({ page }) => {
  await preparePage(page);
  const state = structuredClone(snapshot);
  state.data.templates = { [template.id]: template };
  await useSnapshot(page, state);
});
test("portal sends structured appointment values and required suffixes through the native template envelope", async ({
  page,
}) => {
  const sends: unknown[] = [];
  await page.route("**/v26.0/1000000000000201/messages", async (route) => {
    sends.push(route.request().postDataJSON());
    await route.fulfill({ json: { messages: [{ id: "booking-message" }] } });
  });
  await page.goto("/portal/wabas/1000000000000101/templates");
  const send = page.getByRole("button", {
    name: "Send template message",
    exact: true,
  });
  await expect(send).toBeDisabled();
  await page.getByLabel("Body variable guest").fill("Ana");
  await page
    .getByLabel("Appointment starts", { exact: true })
    .fill("2026-12-20T10:30");
  await page
    .getByLabel("Appointment ends (optional)", { exact: true })
    .fill("2026-12-20T11:30");
  await page
    .getByLabel("Appointment location", { exact: true })
    .fill("North lobby");
  await page.getByLabel("Booking URL suffix", { exact: true }).fill("slot-7");
  await page
    .getByLabel("Management URL suffix", { exact: true })
    .fill("manage-7");
  await expect(send).toBeEnabled();
  await send.click();
  await expect.poll(() => sends.length).toBe(1);
  expect(sends[0]).toMatchObject({
    type: "template",
    to: "15551230001",
    template: {
      name: "portal_appointment",
      language: { code: "en_US" },
      components: [
        {
          type: "body",
          parameters: [{ type: "text", parameter_name: "guest", text: "Ana" }],
        },
        {
          type: "button",
          sub_type: "booking_status",
          index: "0",
          parameters: [
            {
              type: "action",
              action: {
                booking_status: {
                  start_datetime: "2026-12-20T10:30:00.000Z",
                  end_datetime: "2026-12-20T11:30:00.000Z",
                  location: "North lobby",
                  booking_url: "slot-7",
                  booking_management_url: "manage-7",
                },
              },
            },
          ],
        },
      ],
    },
  });
});
test("mobile appointment fields stay usable and incomplete details cannot be submitted", async ({
  page,
}, testInfo) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto("/portal/wabas/1000000000000101/templates");
  await expect(
    page.getByRole("group", { name: "Appointment details" }),
  ).toBeVisible();
  await page
    .getByLabel("Appointment starts", { exact: true })
    .fill("2026-12-20T10:30");
  await page.getByLabel("Appointment location", { exact: true }).fill("Lobby");
  await expect(
    page.getByRole("button", { name: "Send template message", exact: true }),
  ).toBeDisabled();
  await page.screenshot({
    path: testInfo.outputPath("booking-composer-mobile.png"),
    fullPage: true,
  });
});
