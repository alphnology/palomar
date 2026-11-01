import { useState } from "react";
import { Button, Dialog } from "../../components/ui/Primitives";
import type { Message } from "../../protocol";
import { FlowPlayer } from "./FlowPlayer";
export function FlowMessage({
  message,
  disabled,
  reply,
}: {
  message: Message;
  disabled: boolean;
  reply: (body: object) => Promise<boolean>;
}) {
  const [open, setOpen] = useState(false);
  const flow = message.flow;
  if (!flow) return null;
  return (
    <div className="flow-invitation">
      {flow.header && <strong>{flow.header}</strong>}
      {flow.footer && <small>{flow.footer}</small>}
      <Button
        type="button"
        disabled={disabled || !["delivered", "read"].includes(message.status)}
        onClick={() => setOpen(true)}
      >
        {flow.cta}
      </Button>
      {open && (
        <Dialog title={flow.name} close={() => setOpen(false)}>
          <FlowPlayer
            definition={flow.definition}
            start={flow.screen}
            data={flow.data}
            disabled={disabled}
            complete={async (steps) => {
              const accepted = await reply({
                type: "flow_completion",
                context: { message_id: message.id },
                flow_completion: { steps },
              });
              if (accepted) setOpen(false);
              return accepted;
            }}
          />
          <Button type="button" onClick={() => setOpen(false)}>
            Close Flow
          </Button>
        </Dialog>
      )}
    </div>
  );
}
