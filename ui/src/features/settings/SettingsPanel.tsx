import { Button } from "../../components/ui/Primitives";
import { useState } from "react";
import type { Snapshot } from "../../protocol";

const delays = [
  ["sent_delay_ms", "Accepted → sent delay", 0, 60000],
  ["delivered_delay_ms", "Sent → delivered delay", 0, 60000],
  ["auto_read_delay_ms", "Delivered → automatic read delay", 0, 60000],
  ["template_review_delay_ms", "Template review delay", 0, 60000],
  ["webhook_timeout_ms", "Webhook timeout", 1, 10000],
  ["webhook_retry_delay_ms", "Webhook retry backoff", 1, 10000],
  ["webhook_max_attempts", "Webhook attempts", 1, 5],
] as const;
const toggles = [
  ["auto_read", "Read delivered messages automatically while users are online"],
  ["enforce_window", "Enforce 24-hour service window"],
  ["auto_create_sessions", "Create unknown users automatically"],
  ["auto_review_templates", "Review new templates automatically"],
] as const;

export { controlRequest } from "../../lib/api/client";
import { controlRequest } from "../../lib/api/client";
import { Form } from "../../components/ui/Form";

export function SettingsPanel({
  state,
  connected,
}: {
  state: Snapshot | null;
  connected: boolean;
}) {
  const [draft, setDraft] = useState<Partial<Snapshot["settings"]>>({});
  const [busy, setBusy] = useState(false);
  const [issue, setIssue] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const current = state ? { ...state.settings, ...draft } : null;
  return (
    <section className="panel quick-send">
      <h2>Runtime settings</h2>
      <p className="muted">
        How fast messages move through their statuses, how webhooks retry, and
        what Palomar does for you automatically. Changes apply to new work;
        anything already scheduled keeps its timing. Resetting the instance
        keeps these settings, and restarting Palomar returns to its startup
        defaults.
      </p>
      {current && (
        <Form
          onSubmit={(event) => {
            event.preventDefault();
            setBusy(true);
            setIssue(null);
            setNotice(null);
            void controlRequest("/_palomar/settings", "PUT", draft)
              .then(() => {
                setDraft({});
                setNotice("Settings saved.");
              })
              .catch((error: unknown) =>
                setIssue(
                  error instanceof Error ? error.message : "Update failed.",
                ),
              )
              .finally(() => setBusy(false));
          }}
        >
          <label>
            Graph authentication
            <select
              value={current.auth_mode}
              disabled={busy || !connected}
              onChange={(event) =>
                setDraft({
                  ...draft,
                  auth_mode: event.target.value as "lenient" | "strict",
                })
              }
            >
              <option value="lenient">Lenient</option>
              <option value="strict">Strict</option>
            </select>
          </label>
          <p className="muted">
            Lenient accepts any token. Strict accepts only the admin token and
            the scoped tokens issued below, like the real Graph API would.
          </p>
          <div className="send-fields">
            {delays.map(([key, label, min, max]) => (
              <label key={key}>
                {label}
                {key !== "webhook_max_attempts" ? " (ms)" : ""}
                <input
                  type="number"
                  min={min}
                  max={max}
                  step={1}
                  required
                  value={current[key]}
                  disabled={busy || !connected}
                  onChange={(event) =>
                    setDraft({ ...draft, [key]: event.target.valueAsNumber })
                  }
                />
              </label>
            ))}
          </div>
          {toggles.map(([key, label]) => (
            <label key={key} className="checkbox-row">
              <input
                type="checkbox"
                checked={current[key]}
                disabled={busy || !connected}
                onChange={(event) =>
                  setDraft({ ...draft, [key]: event.target.checked })
                }
              />
              {label}
            </label>
          ))}
          <Button
            variant="primary"
            disabled={busy || !connected || Object.keys(draft).length === 0}
          >
            Save runtime settings
          </Button>
          <Button
            type="button"
            disabled={busy || Object.keys(draft).length === 0}
            onClick={() => setDraft({})}
          >
            Discard edits
          </Button>
        </Form>
      )}
      {issue && (
        <p role="alert" className="notice error">
          {issue}
        </p>
      )}
      {notice && (
        <p role="status" className="notice success">
          {notice}
        </p>
      )}
    </section>
  );
}
