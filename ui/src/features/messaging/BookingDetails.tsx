import { BookingNotes } from "./BookingNotes";
import { useEffect, useRef, useState } from "react";
import { Button, Dialog } from "../../components/ui/Primitives";
import type { BookingDetails as Details } from "../../protocol";

function BookingLink({ url, label }: { url?: string; label: string }) {
  if (!url) return null;
  let href: string | null = null;
  try {
    const parsed = new URL(url);
    if (["http:", "https:"].includes(parsed.protocol)) href = parsed.href;
  } catch {
    // A restored or older message can contain an invalid link. Show only text.
  }
  return href ? (
    <p>
      <a href={href} target="_blank" rel="noopener noreferrer">
        {label}
      </a>
    </p>
  ) : (
    <p>
      {label}: {url}
    </p>
  );
}

export function BookingDetails({
  booking,
  disabled,
}: {
  booking: Details;
  disabled: boolean;
}) {
  const [open, setOpen] = useState(false);
  const trigger = useRef<HTMLButtonElement>(null);
  const wasOpen = useRef(false);
  useEffect(() => {
    if (!open && wasOpen.current) trigger.current?.focus();
    wasOpen.current = open;
  }, [open]);
  return (
    <>
      <button
        ref={trigger}
        type="button"
        disabled={disabled}
        onClick={() => setOpen(true)}
      >
        View details
      </button>
      {open && (
        <Dialog title="Booking details" close={() => setOpen(false)}>
          <dl>
            <dt>Starts</dt>
            <dd>
              <time dateTime={booking.start_datetime}>
                {booking.start_datetime}
              </time>
            </dd>
            {booking.end_datetime && (
              <>
                <dt>Ends</dt>
                <dd>
                  <time dateTime={booking.end_datetime}>
                    {booking.end_datetime}
                  </time>
                </dd>
              </>
            )}
            {booking.location && (
              <>
                <dt>Location</dt>
                <dd>{booking.location}</dd>
              </>
            )}
            {booking.phone_number && (
              <>
                <dt>Phone</dt>
                <dd>{booking.phone_number}</dd>
              </>
            )}
            {booking.email && (
              <>
                <dt>Email</dt>
                <dd>{booking.email}</dd>
              </>
            )}
            {booking.notes && (
              <>
                <dt>Notes</dt>
                <dd>
                  <BookingNotes text={booking.notes} />
                </dd>
              </>
            )}
          </dl>
          <BookingLink url={booking.booking_url} label="Booking" />
          <BookingLink
            url={booking.booking_management_url}
            label="Manage booking"
          />
          <Button onClick={() => setOpen(false)}>Close</Button>
        </Dialog>
      )}
    </>
  );
}
