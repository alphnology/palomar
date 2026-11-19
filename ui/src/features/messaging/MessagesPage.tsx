// The Messages page picks who is sending and who receives once; every sender below uses it.
import { useState } from "react";
import type { Snapshot } from "../../protocol";
import { PhonePicker, resolvePhone } from "../phones/PhonePicker";
import { TokenField } from "../../components/ui/TokenField";
import { QuickSend } from "./QuickSend";
import { StructuredPanel } from "./StructuredMessages";
import { ReactionPanel } from "./ConversationActions";
import { MessageLog } from "./MessageLog";

export function MessagesPage({
  state,
  connected,
}: {
  state: Snapshot;
  connected: boolean;
}) {
  const [phoneId, setPhoneId] = useState<string | null>(null);
  const [to, setTo] = useState(
    Object.keys(state.data.sessions)[0] ?? "15551230001",
  );
  const phone = resolvePhone(state.data.phone_numbers, phoneId);
  const target = { phone, to: to.trim() };
  return (
    <>
      <section className="panel send-bar" aria-labelledby="send-bar-title">
        <h2 id="send-bar-title">From and to</h2>
        <div className="send-fields">
          <PhonePicker
            label="From"
            phones={Object.values(state.data.phone_numbers)}
            value={phoneId ?? phone?.id}
            onChange={setPhoneId}
            disabled={!connected}
          />
          <label>
            To
            <input
              value={to}
              onChange={(event) => setTo(event.target.value)}
              required
              inputMode="tel"
              maxLength={16}
              placeholder="WhatsApp number, e.g. 15551230001"
            />
          </label>
        </div>
        <TokenField waba={state.data.waba_id} disabled={!connected} />
      </section>
      <QuickSend state={state} connected={connected} target={target} />
      <StructuredPanel state={state} connected={connected} target={target} />
      <ReactionPanel state={state} connected={connected} />
      <MessageLog state={state} />
    </>
  );
}
