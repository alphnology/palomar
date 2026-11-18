import { Field, ResultNotice } from "../../components/ui/Primitives";
import { useCredential } from "../../state/credentials";
import { request as fetch, readJson } from "../../lib/api/client";
import { resultId } from "../../lib/api/messages";
export { templatePreview } from "./preview";
import { TemplateSender } from "./TemplateSender";
import { useState } from "react";
import type { ReactNode } from "react";
import type { Snapshot } from "../../protocol";

export { templateComponents } from "./form";
import { TemplateEditor } from "./TemplateEditor";
import { TemplateCard } from "./TemplateCard";

/** Where a template request's result is shown: beside the control that sent it. */
export type TemplateOrigin = "create" | "send" | "manage";
export function templateOrigin(path: string, method: string): TemplateOrigin {
  if (path.endsWith("/messages")) return "send";
  if (method === "POST" && path.endsWith("/message_templates")) return "create";
  return "manage";
}

/** Names what a template request did, so the notice is specific. */
export function templateOutcome(path: string, method: string): string {
  if (method === "DELETE") return "Template deleted.";
  if (path.endsWith("/messages"))
    return "Template message accepted. Watch the simulator and webhook journal for delivery.";
  if (path.endsWith("/review")) return "Review decision recorded.";
  if (path.endsWith("/message_templates"))
    return "Template created and submitted for review.";
  return "Template edit submitted for review.";
}

export function TemplatePanel({
  state,
  connected,
}: {
  state: Snapshot | null;
  connected: boolean;
}) {
  const [token, setToken] = useCredential(state?.data.waba_id);
  const [selected, setSelected] = useState<string | null>(null);
  const [filter, setFilter] = useState("");
  const [status, setStatus] = useState("");
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<{ text: string; id?: string } | null>(
    null,
  );
  const [origin, setOrigin] = useState<TemplateOrigin>("manage");
  async function run(path: string, method: string, body?: unknown) {
    setOrigin(templateOrigin(path, method));
    setPending(true);
    setError(null);
    setNotice(null);
    try {
      const response = await fetch(path, {
        method,
        headers: {
          Authorization: `Bearer ${token}`,
          "Content-Type": "application/json",
        },
        ...(body === undefined ? {} : { body: JSON.stringify(body) }),
        signal: AbortSignal.timeout(10000),
      });
      setNotice({
        text: templateOutcome(path, method),
        id: resultId(await readJson(response)),
      });
      return true;
    } catch (error) {
      setError(
        error instanceof Error
          ? error.message
          : "Could not reach the emulator.",
      );
      return false;
    } finally {
      setPending(false);
    }
  }
  // Meta's Resumable Upload API: open a session on the app, then send the bytes.
  async function upload(file: File, signal: AbortSignal): Promise<string> {
    const query = new URLSearchParams({
      file_name: file.name,
      file_length: String(file.size),
      file_type: file.type,
    });
    const session = await readJson(
      await fetch(`/v26.0/${state?.data.app_id}/uploads?${query}`, {
        method: "POST",
        headers: { Authorization: `Bearer ${token}` },
        signal,
      }),
    );
    const id =
      session && typeof session === "object" && "id" in session
        ? String(session.id)
        : "";
    if (!id.startsWith("upload:"))
      throw new Error("The emulator did not open an upload session.");
    const done = await readJson(
      await fetch(`/v26.0/${id}`, {
        method: "POST",
        headers: { Authorization: `OAuth ${token}`, file_offset: "0" },
        body: file,
        signal,
      }),
    );
    if (done && typeof done === "object" && "h" in done && done.h)
      return String(done.h);
    throw new Error("The upload did not complete.");
  }
  const disabled = !connected || pending || !state;
  const feedback = (
    <>
      {error && (
        <p className="notice error" role="alert">
          {error}
        </p>
      )}
      {notice && <ResultNotice className="notice success" {...notice} />}
    </>
  );
  const templates = Object.values(state?.data.templates ?? {}).filter(
    (template) =>
      template.name.includes(filter) && (!status || template.status === status),
  );
  return (
    <section className="panel quick-send template-panel">
      <div className="panel-heading">
        <h2>Message templates</h2>
        <span className="tag">TEMPLATE MANAGEMENT</span>
      </div>
      <p className="muted">
        Create, review, and send approved templates locally, with text, media,
        or location headers and buttons. Authentication templates are not yet
        supported.
      </p>
      <Field
        label="Template access token"
        className="credential-field"
        hint="Sent as the bearer token when creating, editing, and sending templates."
      >
        <input
          type="password"
          autoComplete="off"
          value={token}
          onChange={(event) => setToken(event.target.value)}
          disabled={disabled}
        />
      </Field>
      {/* Open the main action while this WABA has no templates yet. Keyed by WABA so the
          choice is made once per account, not reapplied when the first template lands. */}
      <StartsOpen
        key={state?.data.waba_id ?? "loading"}
        className="disclosure"
        open={state !== null && Object.keys(state.data.templates).length === 0}
      >
        <summary>Create a template</summary>
        <TemplateEditor
          wabaId={state?.data.waba_id ?? ""}
          disabled={disabled}
          upload={upload}
          save={(value) =>
            run(
              `/v26.0/${state?.data.waba_id}/message_templates`,
              "POST",
              value,
            )
          }
        />
        {origin === "create" && feedback}
      </StartsOpen>
      <TemplateSender state={state} disabled={disabled} run={run} />
      {origin === "send" && feedback}
      <div className="send-fields">
        <label>
          Filter template names
          <input
            value={filter}
            onChange={(event) => setFilter(event.target.value)}
          />
        </label>
        <label>
          Review status
          <select
            value={status}
            onChange={(event) => setStatus(event.target.value)}
          >
            <option value="">All statuses</option>
            {["PENDING", "APPROVED", "REJECTED", "PAUSED", "DISABLED"].map(
              (value) => (
                <option key={value}>{value}</option>
              ),
            )}
          </select>
        </label>
      </div>
      <div className="template-workspace">
        <aside className="template-list" aria-label="Templates in this WABA">
          {templates.map((template) => (
            <button
              key={template.id}
              disabled={pending}
              className={
                selected === template.id ||
                (!selected && template.id === templates[0]?.id)
                  ? "selected"
                  : ""
              }
              aria-pressed={
                selected === template.id ||
                (!selected && template.id === templates[0]?.id)
              }
              onClick={() => setSelected(template.id)}
            >
              <strong>{template.name}</strong>
              <small>
                {template.language} · {template.status}
              </small>
            </button>
          ))}
        </aside>
        <div>
          {(() => {
            const template = selected
              ? templates.find((template) => template.id === selected)
              : templates[0];
            return template ? (
              <TemplateCard
                key={template.id}
                template={template}
                waba={state?.data.waba_id ?? ""}
                disabled={disabled}
                run={run}
                upload={upload}
              />
            ) : templates.length > 0 ? (
              <p className="empty">Choose a template from this view.</p>
            ) : null;
          })()}
          {origin === "manage" && feedback}
        </div>
      </div>
      {templates.length === 0 && (
        <p className="empty">No templates match this view.</p>
      )}
    </section>
  );
}

/** A disclosure whose initial state is chosen on mount; afterwards only the user toggles it. */
function StartsOpen({
  open,
  className,
  children,
}: {
  open: boolean;
  className: string;
  children: ReactNode;
}) {
  const [isOpen, setOpen] = useState(open);
  return (
    <details
      className={className}
      open={isOpen}
      onToggle={(event) => setOpen(event.currentTarget.open)}
    >
      {children}
    </details>
  );
}
