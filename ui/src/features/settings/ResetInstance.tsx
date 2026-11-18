import { Button } from "../../components/ui/Primitives";
import { useState } from "react";
import { Dialog } from "../../components/ui/Primitives";
import { controlRequest } from "../../lib/api/client";
export function ResetInstance({ connected }: { connected: boolean }) {
  const [confirm, setConfirm] = useState(false);
  const [busy, setBusy] = useState(false);
  const [issue, setIssue] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  async function reset() {
    setBusy(true);
    setIssue(null);
    setNotice(null);
    try {
      await controlRequest("/_palomar/reset", "POST");
      setConfirm(false);
      setNotice(
        "All WABAs restored to the original seeded instance. Request history is retained.",
      );
    } catch (error) {
      setIssue(error instanceof Error ? error.message : "Reset failed.");
    } finally {
      setBusy(false);
    }
  }
  return (
    <section className="panel">
      <h2>Reset entire instance</h2>
      <p className="muted">
        Restore the original seed and remove added WABAs, media, templates, and
        conversations. Runtime settings are retained.
      </p>
      <Button
        variant="danger"
        disabled={busy || !connected}
        onClick={() => setConfirm(true)}
      >
        Restore seeded state
      </Button>
      {confirm && (
        <Dialog
          title="Reset all WABAs?"
          close={() => {
            if (!busy) {
              setConfirm(false);
              setIssue(null);
            }
          }}
        >
          <p>
            This removes the current data for every account, not just the
            selected WABA. Pending work is cancelled.
          </p>
          {/* A modal makes the page inert, so a failure must show in here. */}
          {issue && (
            <p role="alert" className="notice error">
              {issue}
            </p>
          )}
          <div className="dialog-actions">
            <Button
              disabled={busy}
              onClick={() => {
                setConfirm(false);
                setIssue(null);
              }}
            >
              Keep current data
            </Button>
            <Button
              variant="danger"
              disabled={busy || !connected}
              onClick={() => void reset()}
            >
              Reset entire instance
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
