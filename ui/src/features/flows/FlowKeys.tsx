import { useEffect, useState } from "react";
import type { Snapshot } from "../../protocol";
import { Button } from "../../components/ui/Primitives";
import { request, readJson } from "../../lib/api/client";
import { object } from "../../lib/protocol/flows";
import { PhonePicker, resolvePhone } from "../phones/PhonePicker";
import { Form } from "../../components/ui/Form";
export function FlowKeys({
  state,
  token,
  disabled,
  save,
}: {
  state: Snapshot;
  token: string;
  disabled: boolean;
  save: (phone: string, key: string) => Promise<boolean>;
}) {
  const [selected, setSelected] = useState<string | null>(null),
    [pem, setPem] = useState(""),
    [status, setStatus] = useState(""),
    [error, setError] = useState<string | null>(null),
    [reload, setReload] = useState(0),
    [loading, setLoading] = useState(false);
  const phone = resolvePhone(state.data.phone_numbers, selected);
  useEffect(() => {
    const controller = new AbortController();
    setPem("");
    setStatus("");
    setError(null);
    setLoading(false);
    if (!phone) return;
    setLoading(true);
    void request(`/v26.0/${phone.id}/whatsapp_business_encryption`, {
      headers: { Authorization: `Bearer ${token}` },
      signal: controller.signal,
    })
      .then(readJson)
      .then((value) => {
        if (controller.signal.aborted) return;
        // Meta's flat object; `{}` when no key is stored.
        if (!object(value)) throw new Error("Invalid public key response.");
        const key = value.business_public_key === undefined ? undefined : value;
        if (
          key !== undefined &&
          (typeof key.business_public_key !== "string" ||
            !["VALID", "MISMATCH"].includes(
              String(key.business_public_key_signature_status),
            ))
        )
          throw new Error("Invalid public key response.");
        setPem(key ? String(key.business_public_key) : "");
        setStatus(
          key
            ? "Public key registered (local validation)."
            : "No public key registered for this phone.",
        );
      })
      .catch((error) => {
        if (!controller.signal.aborted)
          setError(
            error instanceof Error
              ? error.message
              : "Could not read the public key.",
          );
      })
      .finally(() => {
        if (!controller.signal.aborted) setLoading(false);
      });
    return () => controller.abort();
  }, [phone?.id, token, reload]);
  return (
    <details className="panel disclosure">
      <summary>Endpoint encryption keys</summary>
      <p className="muted">
        Register the endpoint's 2048-bit RSA public key for the sending phone.
        Keep the private key on your endpoint server.
      </p>
      <Form
        onSubmit={(e) => {
          e.preventDefault();
          if (phone)
            void save(phone.id, pem).then((ok) => {
              if (ok) setReload((n) => n + 1);
            });
        }}
      >
        <PhonePicker
          label="Flow encryption phone"
          phones={Object.values(state.data.phone_numbers)}
          value={selected ?? phone?.id}
          onChange={setSelected}
          disabled={disabled || loading}
        />
        <label>
          RSA public key (PEM)
          <textarea
            required
            className="flow-json"
            rows={7}
            maxLength={4096}
            value={pem}
            disabled={disabled || loading || !phone}
            onChange={(e) => setPem(e.target.value)}
          />
        </label>
        <Button disabled={disabled || loading || !phone}>
          Register public key
        </Button>
        {loading && <p role="status">Loading public key…</p>}
        {status && <p role="status">{status}</p>}
        {error && (
          <p className="notice error" role="alert">
            {error}
          </p>
        )}
      </Form>
    </details>
  );
}
