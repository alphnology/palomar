import { Button } from "../../components/ui/Primitives";
import { Dialog } from "../../components/ui/Primitives";
import { request as fetch } from "../../lib/api/client";
import { useState } from "react";
import type { Snapshot } from "../../protocol";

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
      <h2>Manage simulated users</h2>
      <p className="muted">
        Up to 128 users. Deletion keeps conversation history and requires
        pending deliveries to finish.
      </p>
      <form
        onSubmit={(event) => {
          event.preventDefault();
          void run(async () => {
            await change("/_emulator/sessions", "POST", { wa_id: id, name });
            setId("");
            setName("");
          }, "User created.");
        }}
      >
        <label>
          New user number
          <input
            value={id}
            onChange={(event) => setId(event.target.value)}
            placeholder="15551230003"
            required
          />
        </label>
        <label>
          Display name
          <input
            value={name}
            onChange={(event) => setName(event.target.value)}
            maxLength={80}
            required
          />
        </label>
        <Button disabled={!connected || busy || !state}>Create user</Button>
      </form>
      <form
        onSubmit={(event) => {
          event.preventDefault();
          void run(
            () =>
              change(
                `/_emulator/sessions/${encodeURIComponent(selected)}`,
                "PATCH",
                { name: updatedName },
              ),
            "User renamed.",
          );
        }}
      >
        <label>
          Existing user
          <select
            value={exists ? selected : ""}
            onChange={(event) => {
              setSelected(event.target.value);
              setUpdatedName(
                state?.data.sessions[event.target.value]?.name ?? "",
              );
            }}
          >
            <option value="">Choose a user</option>
            {Object.values(state?.data.sessions ?? {}).map((session) => (
              <option key={session.wa_id} value={session.wa_id}>
                {session.name} (+{session.wa_id})
              </option>
            ))}
          </select>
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
        <Button disabled={!connected || busy || !exists}>Rename user</Button>
        <Button
          type="button"
          disabled={!connected || busy || !exists}
          onClick={() => setConfirm(selected)}
        >
          Delete user
        </Button>
      </form>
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
                    `/_emulator/sessions/${encodeURIComponent(confirm)}`,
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
      {issue && (
        <p role="alert" className="notice error">
          {issue}
        </p>
      )}
      {notice && (
        <p role="status" className="notice">
          {notice}
        </p>
      )}
    </section>
  );
}
