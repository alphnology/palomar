import type { Template, TemplateButton } from "../../protocol";
export type BookingButton = Extract<TemplateButton, { type: "BOOKING_STATUS" }>;
export interface AppointmentDraft {
  start: string;
  end: string;
  location: string;
  phone: string;
  email: string;
  bookingSuffix: string;
  managementSuffix: string;
}
export interface Appointment {
  start_datetime: string;
  end_datetime?: string;
  location?: string;
  phone_number?: string;
  email?: string;
  booking_url?: string;
  booking_management_url?: string;
}
export const emptyAppointment: AppointmentDraft = {
  start: "",
  end: "",
  location: "",
  phone: "",
  email: "",
  bookingSuffix: "",
  managementSuffix: "",
};
export function bookingButton(template: Template): BookingButton | undefined {
  return template.components
    .flatMap((component) =>
      component.type === "BUTTONS" ? component.buttons : [],
    )
    .find(
      (button): button is BookingButton => button.type === "BOOKING_STATUS",
    );
}
export function localAppointmentTime(value: string): string | null {
  if (!/^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}$/.test(value)) return null;
  const date = new Date(value);
  if (!Number.isFinite(date.getTime())) return null;
  const pad = (part: number) => String(part).padStart(2, "0");
  const local = `${String(date.getFullYear()).padStart(4, "0")}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}T${pad(date.getHours())}:${pad(date.getMinutes())}`;
  // Reject normalized invalid dates and DST gaps rather than silently moving the appointment.
  return local === value ? date.toISOString() : null;
}
export function appointmentValues(
  draft: AppointmentDraft,
  button: BookingButton,
): Appointment | null {
  const start = localAppointmentTime(draft.start);
  const end = draft.end ? localAppointmentTime(draft.end) : undefined;
  const booking = button.booking_url?.url.endsWith("{{1}}");
  const management = button.booking_management_url?.url.endsWith("{{1}}");
  if (
    !start ||
    end === null ||
    (booking && !draft.bookingSuffix.trim()) ||
    (management && !draft.managementSuffix.trim())
  )
    return null;
  if (
    !draft.location.trim() &&
    !draft.phone.trim() &&
    !(booking && draft.bookingSuffix.trim())
  )
    return null;
  return {
    start_datetime: start,
    ...(end ? { end_datetime: end } : {}),
    ...(draft.location.trim() ? { location: draft.location.trim() } : {}),
    ...(draft.phone.trim() ? { phone_number: draft.phone.trim() } : {}),
    ...(draft.email.trim() ? { email: draft.email.trim() } : {}),
    ...(booking ? { booking_url: draft.bookingSuffix.trim() } : {}),
    ...(management
      ? { booking_management_url: draft.managementSuffix.trim() }
      : {}),
  };
}
