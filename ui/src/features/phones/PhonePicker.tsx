import { useState } from "react";
import { Choices, StaticChoice } from "../../components/ui/Primitives";
import type { PhoneNumber } from "../../protocol";

// Cards stay scannable up to a handful of numbers; larger accounts get a compact select.
export const PHONE_CARD_LIMIT = 5;

export function phoneLabel(phone: PhoneNumber): string {
  return `${phone.verified_name} · ${phone.display_phone_number}`;
}

// null means no explicit selection yet. A missing explicit ID never falls back.
export function resolvePhone(
  phones: Record<string, PhoneNumber>,
  selected: string | null,
  initial?: string,
): PhoneNumber | undefined {
  if (selected !== null) return phones[selected];
  return initial === undefined ? Object.values(phones)[0] : phones[initial];
}

export function PhonePicker({
  label,
  phones,
  value,
  onChange,
  disabled = false,
}: {
  label: string;
  phones: PhoneNumber[];
  value: string | undefined;
  onChange: (id: string) => void;
  disabled?: boolean;
}) {
  const [interactive, setInteractive] = useState(false);
  function choose(id: string) {
    setInteractive(true);
    onChange(id);
  }
  const only = phones.length === 1 ? phones[0] : undefined;
  if (!phones.length)
    return (
      <StaticChoice
        label={label}
        title="No business numbers"
        detail="Add one on the Phone numbers page."
      />
    );
  if (only && value === only.id && !interactive)
    return (
      <StaticChoice
        label={label}
        title={only.verified_name}
        detail={only.display_phone_number}
      />
    );
  if (phones.length <= PHONE_CARD_LIMIT)
    return (
      <Choices
        label={label}
        layout="cards"
        value={value ?? ""}
        missing="The selected business number is unavailable. Choose another number to continue."
        onChange={choose}
        disabled={disabled}
        choices={phones.map((phone) => ({
          value: phone.id,
          title: phone.verified_name,
          detail: phone.display_phone_number,
        }))}
      />
    );
  return (
    <div className="field">
      {value && !phones.some((phone) => phone.id === value) && (
        <small className="field-error" role="alert">
          The selected business number is unavailable. Choose another number to
          continue.
        </small>
      )}
      <label>
        <span className="field-label">{label}</span>
        <select
          value={phones.some((phone) => phone.id === value) ? value : ""}
          onChange={(event) => choose(event.target.value)}
          disabled={disabled}
        >
          <option value="" disabled>
            Choose a business number
          </option>
          {phones.map((phone) => (
            <option key={phone.id} value={phone.id}>
              {phoneLabel(phone)}
            </option>
          ))}
        </select>
      </label>
    </div>
  );
}
