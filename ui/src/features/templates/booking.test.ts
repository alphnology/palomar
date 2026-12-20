import { afterEach, expect, it, vi } from "vitest";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import {
  appointmentValues,
  emptyAppointment,
  localAppointmentTime,
  type BookingButton,
} from "./booking";
import { templateSendPayload } from "./TemplateSender";
import { BookingNotes } from "../messaging/BookingNotes";
import type { Template } from "../../protocol";
afterEach(() => vi.unstubAllEnvs());
it("converts local appointment times to explicit UTC without normalizing invalid dates or DST gaps", () => {
  vi.stubEnv("TZ", "America/New_York");
  expect(localAppointmentTime("2026-12-20T10:30")).toBe(
    "2026-12-20T15:30:00.000Z",
  );
  expect(localAppointmentTime("2026-02-30T10:30")).toBeNull();
  expect(localAppointmentTime("2026-03-08T02:30")).toBeNull();
  expect(localAppointmentTime("not a date")).toBeNull();
});
it("requires the contact and URL suffix fields actually consumed by the existing booking adapter", () => {
  const button: BookingButton = {
    type: "BOOKING_STATUS",
    booking_url: { url: "https://book.example/{{1}}" },
  };
  expect(
    appointmentValues(
      { ...emptyAppointment, start: "2026-12-20T10:30" },
      button,
    ),
  ).toBeNull();
  const appointment = appointmentValues(
    { ...emptyAppointment, start: "2026-12-20T10:30", bookingSuffix: "slot-1" },
    button,
  );
  expect(appointment?.booking_url).toBe("slot-1");
  expect(appointment?.location).toBeUndefined();
  expect(
    appointmentValues(
      { ...emptyAppointment, start: "2026-12-20T10:30", location: "Lobby" },
      { type: "BOOKING_STATUS" },
    )?.location,
  ).toBe("Lobby");
  expect(
    appointmentValues(
      {
        ...emptyAppointment,
        start: "2026-12-20T10:30",
        phone: "+15551234567",
        end: "bad",
      },
      { type: "BOOKING_STATUS" },
    ),
  ).toBeNull();
});
it("sends the documented booking action while preserving named body parameters", () => {
  const template = {
    name: "appointment",
    language: "en_US",
    parameter_format: "NAMED",
    components: [
      { type: "HEADER", format: "TEXT", text: "Appointment" },
      { type: "BODY", text: "Hello {{guest}}" },
      { type: "BUTTONS", buttons: [{ type: "BOOKING_STATUS" }] },
    ],
  } as Template;
  const booking = {
    start_datetime: "2026-12-20T10:30:00.000Z",
    location: "Lobby",
  };
  const payload = templateSendPayload(
    template,
    "15551230001",
    [],
    ["Ana"],
    [],
    undefined,
    { booking },
  );
  expect(payload.template.components).toEqual([
    {
      type: "body",
      parameters: [{ type: "text", parameter_name: "guest", text: "Ana" }],
    },
    {
      type: "button",
      sub_type: "booking_status",
      index: "0",
      parameters: [{ type: "action", action: { booking_status: booking } }],
    },
  ]);
});
it("renders only safe documented note formatting, not embedded HTML or active non-web links", () => {
  const html = renderToStaticMarkup(
    createElement(BookingNotes, {
      text: "*Bold* _italic_ ~strike~ ```code```\n- [Map](https://example.com/map)\n<script>alert(1)</script> [bad](javascript:alert)",
    }),
  );
  expect(html).toContain("<strong>Bold</strong>");
  expect(html).toContain("<em>italic</em>");
  expect(html).toContain("<s>strike</s>");
  expect(html).toContain("<code>code</code>");
  expect(html).toContain("<ul>");
  expect(html).toContain('href="https://example.com/map"');
  expect(html).toContain('rel="noopener noreferrer"');
  expect(html).not.toContain("<script>");
  expect(html).not.toContain('href="javascript:');
  expect(html).toContain("&lt;script&gt;");
});
