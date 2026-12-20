import type { AppointmentDraft, BookingButton } from "./booking";
export function BookingFields({
  value,
  button,
  disabled,
  change,
}: {
  value: AppointmentDraft;
  button: BookingButton;
  disabled: boolean;
  change: (next: AppointmentDraft) => void;
}) {
  const suffix = button.booking_url?.url.endsWith("{{1}}");
  const management = button.booking_management_url?.url.endsWith("{{1}}");
  const fields: {
    key: keyof AppointmentDraft;
    label: string;
    type?: string;
    required?: boolean;
    max?: number;
  }[] = [
    {
      key: "start",
      label: "Appointment starts",
      type: "datetime-local",
      required: true,
    },
    {
      key: "end",
      label: "Appointment ends (optional)",
      type: "datetime-local",
    },
    { key: "location", label: "Appointment location", max: 100 },
    { key: "phone", label: "Appointment phone", type: "tel", max: 64 },
    {
      key: "email",
      label: "Appointment email (optional)",
      type: "email",
      max: 254,
    },
    ...(suffix
      ? [
          {
            key: "bookingSuffix" as const,
            label: "Booking URL suffix",
            required: true,
            max: 2000,
          },
        ]
      : []),
    ...(management
      ? [
          {
            key: "managementSuffix" as const,
            label: "Management URL suffix",
            required: true,
            max: 2000,
          },
        ]
      : []),
  ];
  return (
    <fieldset className="booking-fields" disabled={disabled}>
      <legend>Appointment details</legend>
      <p className="muted">
        Times use your browser’s local time and are sent with an explicit time
        zone. Provide a location, phone number, or a booking URL suffix
        requested below.
      </p>
      {fields.map(({ key, label, type, required, max }) => (
        <label key={key}>
          {label}
          <input
            type={type ?? "text"}
            value={value[key]}
            required={required}
            maxLength={max}
            onChange={(event) =>
              change({ ...value, [key]: event.target.value })
            }
          />
        </label>
      ))}
    </fieldset>
  );
}
