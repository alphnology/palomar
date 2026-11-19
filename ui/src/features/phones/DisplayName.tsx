// A number's display name review and WhatsApp search visibility. Meta reviews a requested
// name; Palomar has no reviewer, so the portal approves or declines it.
import { useState } from "react";
import { Form } from "../../components/ui/Form";
import type { FormEvent } from "react";
import { Button, Choices } from "../../components/ui/Primitives";
import { controlRequest } from "../../lib/api/client";
import { failure } from "../../lib/api/messages";
import type { PhoneNumber, PhoneSettings } from "../../protocol";

/** Meta's documented `rejection_reason` values, in plain words. */
export const REJECTION_REASONS: [string, string][] = [
  ["NAME_FORMAT_UNACCEPTABLE", "The name's format isn't allowed"],
  ["NAME_NOT_CONSISTENT", "Doesn't match the business's branding"],
  ["NAME_ENDCLIENT_NOTRELATED", "Names an unrelated business"],
  ["NAME_INDIVIDUAL_ISSUE", "Includes a person's name"],
  ["NAME_EMPLOYEE_ISSUE", "Includes an employee's name or ID"],
  ["UNKNOWN", "No reason given"],
];

const STATUS_TEXT = {
  PENDING_REVIEW: "is waiting for review",
  APPROVED: "was approved",
  DECLINED: "was declined",
} as const;

export function validDisplayName(name: string) {
  const length = [...name.trim()].length;
  return length >= 2 && length <= 75;
}

export function DisplayNameSettings({
  phone,
  settings,
  disabled,
  run,
}: {
  phone: PhoneNumber;
  settings: PhoneSettings;
  disabled: boolean;
  run: (edge: string, body: unknown, success: string) => Promise<boolean>;
}) {
  const [name, setName] = useState("");
  const [reason, setReason] = useState("NAME_FORMAT_UNACCEPTABLE");
  const [reviewing, setReviewing] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const change = settings.name_change;
  const pending = change?.status === "PENDING_REVIEW";

  async function request(event: FormEvent) {
    event.preventDefault();
    if (
      await run(
        "",
        { new_display_name: name.trim() },
        "Name change requested. Approve or decline it below.",
      )
    )
      setName("");
  }
  async function review(decision: "APPROVED" | "REJECTED") {
    setReviewing(true);
    setError(null);
    try {
      await controlRequest(
        `/_palomar/phone_numbers/${encodeURIComponent(phone.id)}/name_review`,
        "POST",
        decision === "REJECTED"
          ? { decision, rejection_reason: reason }
          : { decision },
      );
    } catch (problem) {
      setError(failure(problem));
    } finally {
      setReviewing(false);
    }
  }

  return (
    <details className="disclosure">
      <summary>Display name and search</summary>
      <p className="muted">
        Customers see <strong>{phone.verified_name}</strong> at the top of the
        chat.
        {change && (
          <>
            {" "}
            The requested name <strong>{change.display_name}</strong>{" "}
            {STATUS_TEXT[change.status]}.
          </>
        )}
      </p>
      {pending ? (
        <div className="name-review">
          <p className="muted">
            WhatsApp would review this name. Here you decide. Either way, apps
            subscribed to <code>phone_number_name_update</code> get a webhook.
          </p>
          <label>
            Reason to decline
            <select
              value={reason}
              onChange={(event) => setReason(event.target.value)}
              disabled={disabled || reviewing}
            >
              {REJECTION_REASONS.map(([value, label]) => (
                <option key={value} value={value}>
                  {label}
                </option>
              ))}
            </select>
          </label>
          <div className="phone-actions">
            <Button
              variant="primary"
              disabled={disabled || reviewing}
              onClick={() => void review("APPROVED")}
            >
              Approve name
            </Button>
            <Button
              disabled={disabled || reviewing}
              onClick={() => void review("REJECTED")}
            >
              Decline name
            </Button>
          </div>
          {error && (
            <p className="notice error" role="alert">
              {error}
            </p>
          )}
        </div>
      ) : (
        <Form onSubmit={(event) => void request(event)}>
          <label>
            New display name
            <input
              value={name}
              maxLength={75}
              onChange={(event) => setName(event.target.value)}
              disabled={disabled}
            />
          </label>
          <div className="phone-actions">
            <Button
              variant="primary"
              disabled={disabled || !validDisplayName(name)}
            >
              Request name change
            </Button>
            <small className="field-hint">2 to 75 characters.</small>
          </div>
        </Form>
      )}
      <Choices
        label="WhatsApp search"
        value={settings.search_visibility}
        disabled={disabled}
        onChange={(value) =>
          void run(
            "",
            { search_visibility: value },
            value === "VISIBLE"
              ? "The number shows in WhatsApp search."
              : "The number is hidden from WhatsApp search.",
          )
        }
        choices={[
          {
            value: "VISIBLE",
            title: "Visible",
            detail: "People can find this number by searching WhatsApp.",
          },
          {
            value: "HIDDEN",
            title: "Hidden",
            detail: "The number doesn't appear in WhatsApp search.",
          },
        ]}
      />
    </details>
  );
}
