import {
  Button,
  ConfirmButton,
  CopyButton,
} from "../../components/ui/Primitives";
import { useEffect, useRef, useState } from "react";
import type { Snapshot } from "../../lib/protocol";
import {
  credentialList,
  issuedCredential,
  requestCredentials,
} from "./credentials";
import type { Credential } from "./credentials";
export function CredentialsPanel({
  state,
  connected,
}: {
  state: Snapshot | null;
  connected: boolean;
}) {
  const revision = useRef(0);
  const [entries, setEntries] = useState<Credential[]>([]);
  const [name, setName] = useState("");
  const [waba, setWaba] = useState("");
  const [access, setAccess] = useState("read_only");
  const [secret, setSecret] = useState<{ id: string; token: string } | null>(
    null,
  );
  const [revealToken, setRevealToken] = useState(false);
  const [busy, setBusy] = useState(false);
  const [issue, setIssue] = useState<string | null>(null);
  const [notice, setNotice] = useState("");
  async function refresh(signal?: AbortSignal) {
    const ticket = ++revision.current;
    const values = credentialList(
      await requestCredentials("GET", undefined, undefined, signal),
    );
    if (ticket !== revision.current) return;
    setEntries(values);
    setSecret((current) =>
      current && values.some((entry) => entry.id === current.id)
        ? current
        : null,
    );
  }
  useEffect(() => {
    if (!connected) return;
    const controller = new AbortController();
    void refresh(controller.signal).catch(() => {
      if (!controller.signal.aborted)
        setIssue("Could not load credential metadata.");
    });
    return () => controller.abort();
  }, [connected, state?.data.wabas]);
  async function action(work: () => Promise<void>) {
    revision.current += 1;
    setBusy(true);
    setIssue(null);
    setNotice("");
    try {
      await work();
    } catch (error) {
      setIssue(
        error instanceof Error && error.message
          ? `Credential request failed: ${error.message}`
          : "Credential request failed. Refresh metadata and retry.",
      );
    } finally {
      setBusy(false);
    }
  }
  const owner = state?.data.wabas[waba] ? waba : "";
  return (
    <section className="panel quick-send">
      <h2>Scoped credentials</h2>
      <p className="muted">
        Issue a token for one WABA's Graph resources. Local admin controls and
        the live stream remain instance-wide. Tokens expire on restart or
        instance reset.
      </p>
      {state?.settings.auth_mode === "lenient" && (
        <p className="notice">
          Lenient mode still accepts arbitrary nonreserved tokens with admin
          access. Enable strict authentication in runtime settings to require
          configured or issued credentials.
        </p>
      )}
      <form
        onSubmit={(event) => {
          event.preventDefault();
          void action(async () => {
            const issued = issuedCredential(
              await requestCredentials("POST", {
                name,
                waba_id: owner,
                access,
              }),
            );
            // Retain the secret immediately; a failed metadata refresh must not lose the only copy.
            revision.current += 1;
            setSecret({ id: issued.data.id, token: issued.access_token });
            setRevealToken(false);
            setEntries((entries) => [...entries, issued.data]);
            setName("");
            setNotice(
              "Credential issued. Copy the token now; it cannot be retrieved again.",
            );
          });
        }}
      >
        <div className="send-fields">
          <label>
            Credential name
            <input
              value={name}
              onChange={(event) => setName(event.target.value)}
              required
              maxLength={100}
              disabled={busy || !connected}
            />
          </label>
          <label>
            Credential WABA
            <select
              value={owner}
              required
              onChange={(event) => setWaba(event.target.value)}
              disabled={busy || !connected}
            >
              <option value="" disabled>
                Choose a WABA
              </option>
              {Object.values(state?.data.wabas ?? {}).map((waba) => (
                <option key={waba.id} value={waba.id}>
                  {state?.data.businesses[waba.business_id]?.name} / {waba.name}{" "}
                  · {waba.id}
                </option>
              ))}
            </select>
          </label>
          <label>
            Credential access
            <select
              value={access}
              onChange={(event) => setAccess(event.target.value)}
              disabled={busy || !connected}
            >
              <option value="read_only">Read only</option>
              <option value="read_write">Read and write</option>
            </select>
          </label>
        </div>
        <div className="form-actions">
          <Button variant="primary" disabled={busy || !connected || !owner}>
            Issue scoped token
          </Button>
          {!owner && connected && (
            <small className="field-hint">
              Choose a WABA to issue a token.
            </small>
          )}
        </div>
      </form>
      {issue && (
        <p className="notice error" role="alert">
          {issue}
        </p>
      )}
      {notice && (
        <p className="notice success" role="status">
          {notice}
        </p>
      )}
      {secret && (
        <div className="panel">
          {/* Shown once: a password field cannot be copied from, and plain-http
              origins have no clipboard API, so offer a revealable text field
              plus CopyButton's select-to-copy fallback. */}
          <label>
            New scoped token
            <input
              type={revealToken ? "text" : "password"}
              readOnly
              value={secret.token}
              autoComplete="off"
              spellCheck={false}
              onFocus={(event) => {
                setRevealToken(true);
                event.currentTarget.select();
              }}
            />
          </label>
          <p className="muted">
            Copy it now: the token is not shown again after you dismiss it.
          </p>
          <div className="form-actions">
            <CopyButton value={secret.token} label="Copy scoped token" />
            <Button
              type="button"
              aria-pressed={revealToken}
              onClick={() => setRevealToken((shown) => !shown)}
            >
              {revealToken ? "Hide token" : "Show token"}
            </Button>
            <Button
              onClick={() => {
                setSecret(null);
                setRevealToken(false);
                setNotice("");
              }}
            >
              Dismiss token
            </Button>
          </div>
        </div>
      )}
      <div className="table-heading">
        <h3 id="scoped-credentials">Active scoped credentials</h3>
        <Button
          disabled={busy || !connected}
          onClick={() => void action(() => refresh())}
        >
          Refresh credentials
        </Button>
      </div>
      <div className="table-scroll">
        <table aria-labelledby="scoped-credentials">
          <thead>
            <tr>
              <th>Name</th>
              <th>WABA</th>
              <th>Access</th>
              <th>Action</th>
            </tr>
          </thead>
          <tbody>
            {entries.map((entry) => (
              <tr key={entry.id}>
                <td>{entry.name}</td>
                <td>
                  {state?.data.wabas[entry.waba_id]?.name ??
                    "Account unavailable"}
                  <br />
                  <code>{entry.waba_id}</code>
                </td>
                <td>{entry.access}</td>
                <td>
                  <ConfirmButton
                    disabled={busy || !connected}
                    aria-label={`Revoke ${entry.name}`}
                    title="Revoke credential?"
                    description={`Revoke ${entry.name}? Clients using this token get authentication errors immediately. This cannot be undone.`}
                    confirmLabel="Revoke credential"
                    cancelLabel="Keep credential"
                    onConfirm={() =>
                      action(async () => {
                        await requestCredentials("DELETE", undefined, entry.id);
                        await refresh();
                        setNotice("Credential revoked.");
                      })
                    }
                  >
                    Revoke
                  </ConfirmButton>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      {entries.length === 0 && (
        <p className="empty">No active scoped credentials.</p>
      )}
    </section>
  );
}
