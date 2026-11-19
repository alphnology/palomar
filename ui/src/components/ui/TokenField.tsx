// One access token serves every form of an account; forms show which one they use and
// open the field only when someone wants a different token.
import { useState } from "react";
import { useCredential, useDefaultToken } from "../../state/credentials";
import { Button } from "./Primitives";

export function TokenField({
  waba,
  label = "Access token",
  disabled = false,
}: {
  waba?: string;
  label?: string;
  disabled?: boolean;
}) {
  const [token, setToken] = useCredential(waba);
  const fallback = useDefaultToken();
  const [editing, setEditing] = useState(false);
  // An empty token cannot send anything, so the field stays open until one is set.
  if (editing || !token.trim())
    return (
      <div className="field credential-field">
        <div className="token-edit">
          <label>
            <span className="field-label">{label}</span>
            <input
              type="password"
              autoComplete="off"
              value={token}
              disabled={disabled}
              onChange={(event) => setToken(event.target.value)}
            />
          </label>
          {token.trim() && (
            <Button type="button" onClick={() => setEditing(false)}>
              Done
            </Button>
          )}
        </div>
        <small className="field-hint">
          Used for this account&apos;s requests. Change the default in Settings.
        </small>
      </div>
    );
  return (
    <div className="token-summary">
      <span>
        {token === fallback
          ? "Using your default access token."
          : "Using a different access token for this account."}
      </span>
      <button
        type="button"
        className="link-button"
        disabled={disabled}
        onClick={() => setEditing(true)}
      >
        Change token
      </button>
    </div>
  );
}
