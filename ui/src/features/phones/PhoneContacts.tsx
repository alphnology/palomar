import { Button } from "../../components/ui/Primitives";
import { useState } from "react";
import type { FormEvent } from "react";
import type { QrCode } from "../../protocol";
import { Form } from "../../components/ui/Form";

type Run = (
  edge: string,
  body: unknown,
  success: string,
  method?: string,
) => Promise<boolean>;

export function PhoneContacts({
  users,
  codes,
  disabled,
  run,
}: {
  users: string[];
  codes: QrCode[];
  disabled: boolean;
  run: Run;
}) {
  const [user, setUser] = useState("15551230001");
  const [message, setMessage] = useState("");
  async function block(event: FormEvent) {
    event.preventDefault();
    await run(
      "block_users",
      { messaging_product: "whatsapp", block_users: [{ user }] },
      "User blocked for this business number.",
    );
  }
  async function create(event: FormEvent) {
    event.preventDefault();
    if (
      await run(
        "message_qrdls",
        { prefilled_message: message },
        "Local QR preview link created.",
      )
    )
      setMessage("");
  }
  return (
    <>
      <details className="disclosure">
        <summary>Blocked users ({users.length})</summary>
        <p className="muted">
          Blocked users cannot receive new business sends. Their messages remain
          in the simulator without webhook delivery or a new service window.
        </p>
        <Form onSubmit={(event) => void block(event)}>
          <label>
            User number
            <input
              inputMode="tel"
              required
              maxLength={16}
              value={user}
              onChange={(event) => setUser(event.target.value)}
              disabled={disabled}
            />
          </label>
          <Button disabled={disabled}>Block user</Button>
        </Form>
        <ul>
          {users.map((id) => (
            <li key={id}>
              +{id}{" "}
              <Button
                disabled={disabled}
                aria-label={`Unblock ${id}`}
                onClick={() =>
                  void run(
                    "block_users",
                    {
                      messaging_product: "whatsapp",
                      block_users: [{ user: id }],
                    },
                    "User unblocked.",
                    "DELETE",
                  )
                }
              >
                Unblock
              </Button>
            </li>
          ))}
        </ul>
        {users.length === 0 && <p className="muted">No users blocked.</p>}
      </details>
      <details className="disclosure">
        <summary>QR preview links ({codes.length})</summary>
        <p className="muted">
          Manage prefilled messages and preview them locally. PNG/SVG QR images
          are not yet available. Previewing a link does not send a message.
        </p>
        <Form onSubmit={(event) => void create(event)}>
          <label>
            New prefilled message
            <input
              maxLength={140}
              value={message}
              onChange={(event) => setMessage(event.target.value)}
              disabled={disabled}
            />
          </label>
          <Button disabled={disabled || codes.length >= 64}>
            Create preview link
          </Button>
        </Form>
        {codes.map((code) => (
          <QrEditor key={code.code} code={code} disabled={disabled} run={run} />
        ))}
        {codes.length === 0 && <p className="muted">No preview links yet.</p>}
      </details>
    </>
  );
}

function QrEditor({
  code,
  disabled,
  run,
}: {
  code: QrCode;
  disabled: boolean;
  run: Run;
}) {
  const [draft, setDraft] = useState<string | null>(null);
  async function save(event: FormEvent) {
    event.preventDefault();
    if (
      await run(
        "message_qrdls",
        { code: code.code, prefilled_message: draft ?? code.prefilled_message },
        "Prefilled message updated.",
      )
    )
      setDraft(null);
  }
  return (
    <Form onSubmit={(event) => void save(event)} className="qr-editor">
      <label>
        Message for {code.code}
        <input
          maxLength={140}
          value={draft ?? code.prefilled_message}
          onChange={(event) => setDraft(event.target.value)}
          disabled={disabled}
        />
      </label>
      <div className="phone-actions">
        <Button disabled={disabled || draft === null}>Update message</Button>
        <Button
          type="button"
          disabled={disabled}
          onClick={() =>
            void run(
              "message_qrdls",
              { code: code.code },
              "QR preview link deleted.",
              "DELETE",
            )
          }
        >
          Delete link
        </Button>
        <a
          className="secondary"
          href={`/simulator?qr=${encodeURIComponent(code.code)}`}
        >
          Preview in simulator
        </a>
      </div>
    </Form>
  );
}
