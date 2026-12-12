import { Button } from "../../components/ui/Primitives";
import type { Call, PhoneNumber, Session, Snapshot } from "../../protocol";

const CALL_LABELS: Record<Call["state"], string> = {
  ringing: "Calling…",
  pre_accepted: "Connecting…",
  ongoing: "In call",
  ended: "Call ended",
};
const INCOMING = "Incoming call…";

/** The user's live call with this business number, if any. */
export function activeCall(
  state: Snapshot,
  session: Session,
  phone: PhoneNumber | undefined,
): Call | undefined {
  return state.data.calls?.find(
    (call) =>
      call.state !== "ended" &&
      call.wa_id === session.wa_id &&
      call.phone_number_id === phone?.id,
  );
}

/**
 * Voice call signaling from the simulated user: call the business while its calling is
 * enabled, answer or decline the business's calls, and hang up. Palomar sends the
 * `calls` webhooks; no audio flows.
 */
export function CallControl({
  state,
  session,
  phone,
  disabled,
  action,
}: {
  state: Snapshot;
  session: Session;
  phone: PhoneNumber | undefined;
  disabled: boolean;
  action: (path: string, method: string, payload: unknown) => Promise<boolean>;
}) {
  const call = activeCall(state, session, phone);
  const callPath = (verb: string) =>
    `/_palomar/calls/${encodeURIComponent(call?.id ?? "")}/${verb}`;
  if (call?.direction === "BUSINESS_INITIATED" && call.state === "ringing")
    return (
      <span className="chat-call" role="status">
        <span>{INCOMING}</span>
        <Button
          disabled={disabled}
          aria-label={`Answer the call as ${session.name}`}
          onClick={() => void action(callPath("answer"), "POST", {})}
        >
          Answer
        </Button>
        <Button
          variant="danger"
          disabled={disabled}
          aria-label={`Decline the call as ${session.name}`}
          onClick={() => void action(callPath("hangup"), "POST", {})}
        >
          Decline
        </Button>
      </span>
    );
  if (call)
    return (
      <span className="chat-call" role="status">
        <span>{CALL_LABELS[call.state]}</span>
        <Button
          variant="danger"
          disabled={disabled}
          aria-label={`Hang up the call as ${session.name}`}
          onClick={() => void action(callPath("hangup"), "POST", {})}
        >
          Hang up
        </Button>
      </span>
    );
  const enabled =
    !!phone &&
    state.data.phone_settings[phone.id]?.calling?.status === "ENABLED";
  return (
    <Button
      disabled={disabled || !enabled || !session.online}
      title={
        enabled
          ? undefined
          : "Enable calling for this business number with POST /{phone}/settings."
      }
      aria-label={`Call ${phone?.verified_name ?? "the business"} as ${session.name}`}
      onClick={() =>
        void action(`/_palomar/sessions/${session.wa_id}/calls`, "POST", {
          phone_number_id: phone?.id,
        })
      }
    >
      Call
    </Button>
  );
}
