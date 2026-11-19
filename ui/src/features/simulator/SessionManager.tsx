import { LongSelect } from "../../components/ui/LongSelect";
import { Button } from "../../components/ui/Primitives";
import { Dialog } from "../../components/ui/Primitives";
import { request as fetch } from "../../lib/api/client";
import { useRef, useState } from "react";
import type { Snapshot } from "../../protocol";
import { Form } from "../../components/ui/Form";

async function change(path: string, method: string, body?: object) {
  await fetch(path, {
    method,
    headers: { "Content-Type": "application/json" },
    ...(body ? { body: JSON.stringify(body) } : {}),
    signal: AbortSignal.timeout(10000),
  });
}

export function SessionManager({
  state,
  connected,
}: {
  state: Snapshot | null;
  connected: boolean;
}) {
  const [confirm, setConfirm] = useState<string | null>(null);
  const [id, setId] = useState("");
  const [name, setName] = useState("");
  const draftRevision = useRef(0);
  const [updatedName, setUpdatedName] = useState("");
  const [selected, setSelected] = useState("");
  const [busy, setBusy] = useState(false);
  const [issue, setIssue] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const exists = !!state?.data.sessions[selected];
  async function run(action: () => Promise<void>, message: string) {
    setBusy(true);
    setIssue(null);
    setNotice(null);
    try {
      await action();
      setNotice(message);
    } catch (error) {
      setIssue(
        error instanceof Error ? error.message : "Session update failed.",
      );
    } finally {
      setBusy(false);
    }
  }
  return (
    <section className="panel quick-send">
      <p className="muted">
        Up to 128 users. Deletion keeps conversation history and requires
        pending deliveries to finish.
      </p>
      <Form
        onSubmit={(event) => {
          event.preventDefault();
          const submittedRevision = draftRevision.current;
          void run(async () => {
            await change("/_palomar/sessions", "POST", { wa_id: id, name });
            if (draftRevision.current === submittedRevision) {
              setId("");
              setName("");
            }
          }, "User created.");
        }}
      >
        <div className="form-grid">
          <label>
            New user number
            <input
              value={id}
              onChange={(event) => {
                draftRevision.current += 1;
                setId(event.target.value);
              }}
              placeholder="15551230003"
              required
            />
          </label>
          <label>
            Display name
            <input
              value={name}
              onChange={(event) => {
                draftRevision.current += 1;
                setName(event.target.value);
              }}
              maxLength={80}
              required
            />
          </label>
        </div>
        <div className="form-actions">
          <Button variant="primary" disabled={!connected || busy || !state}>
            Create user
          </Button>
        </div>
      </Form>
      <Form
        onSubmit={(event) => {
          event.preventDefault();
          void run(
            () =>
              change(
                `/_palomar/sessions/${encodeURIComponent(selected)}`,
                "PATCH",
                { name: updatedName },
              ),
            "User renamed.",
          );
        }}
      >
        <div className="form-grid">
          <label>
            Existing user
            <LongSelect
              value={exists ? selected : ""}
              placeholder="Choose a user"
              onChange={(value) => {
                setSelected(value);
                setUpdatedName(state?.data.sessions[value]?.name ?? "");
              }}
              options={Object.values(state?.data.sessions ?? {}).map(
                (session) => ({
                  value: session.wa_id,
                  label: `${session.name} (+${session.wa_id})`,
                }),
              )}
            />
          </label>
          <label>
            Updated name
            <input
              value={updatedName}
              onChange={(event) => setUpdatedName(event.target.value)}
              maxLength={80}
              required
            />
          </label>
        </div>
        <div className="form-actions">
          <Button disabled={!connected || busy || !exists}>Rename user</Button>
          <Button
            type="button"
            variant="danger"
            disabled={!connected || busy || !exists}
            onClick={() => setConfirm(selected)}
          >
            Delete user
          </Button>
        </div>
      </Form>
      {confirm && (
        <Dialog
          title="Delete simulated user?"
          close={() => {
            if (!busy) setConfirm(null);
          }}
        >
          <p>
            Delete {state?.data.sessions[confirm]?.name ?? confirm}?
            Conversation history is retained.
          </p>
          {/* A modal makes the page inert, so a failure must show in here. */}
          {issue && (
            <p role="alert" className="notice error">
              {issue}
            </p>
          )}
          <div className="dialog-actions">
            <Button disabled={busy} onClick={() => setConfirm(null)}>
              Keep user
            </Button>
            <Button
              variant="danger"
              disabled={busy || !connected}
              onClick={() =>
                void run(async () => {
                  await change(
                    `/_palomar/sessions/${encodeURIComponent(confirm)}`,
                    "DELETE",
                  );
                  setConfirm(null);
                }, "User deleted. Conversation history retained.")
              }
            >
              Confirm user deletion
            </Button>
          </div>
        </Dialog>
      )}
      {issue && !confirm && (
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
