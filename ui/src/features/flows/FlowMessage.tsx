import { isDelivered, messageFlow } from "../../lib/protocol/messages";
import { useState, useEffect, useRef, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { Dialog } from "../../components/ui/Primitives";
import type { Message } from "../../protocol";
import { EndpointPlayer } from "./EndpointPlayer";
import { FlowPlayer } from "./FlowPlayer";
export function FlowMessage({
  message,
  disabled,
  business,
  surface,
  reply,
}: {
  message: Message;
  disabled: boolean;
  business?: string;
  /**
   * Where an open Flow renders: WhatsApp Web opens a Flow in a panel beside the
   * conversation and the phone apps over the whole screen. Without one (the
   * portal), a Flow opens in a dialog.
   */
  surface?: HTMLElement | null;
  reply: (body: object) => Promise<boolean>;
}) {
  const [open, setOpen] = useState(false);
  const flow = messageFlow(message);
  useEffect(() => {
    if (flow?.completed) setOpen(false);
  }, [flow?.completed]);
  if (!flow) return null;
  const close = () => setOpen(false);
  const player = flow.endpoint ? (
    <EndpointPlayer
      message={message}
      disabled={disabled}
      close={close}
      business={business}
    />
  ) : (
    <FlowPlayer
      definition={flow.definition}
      start={flow.screen}
      data={flow.data}
      disabled={disabled}
      close={close}
      business={business}
      complete={async (steps) => {
        const accepted = await reply({
          type: "flow_completion",
          context: { message_id: message.id },
          flow_completion: { steps },
        });
        if (accepted) close();
        return accepted;
      }}
    />
  );
  return (
    <div className="flow-invitation">
      {flow.header && <strong>{flow.header}</strong>}
      {flow.footer && <small>{flow.footer}</small>}
      {/* WhatsApp keeps the label and greys it once the Flow is answered. */}
      <button
        type="button"
        className="wa-action"
        disabled={disabled || flow.completed || !isDelivered(message.status)}
        onClick={() => setOpen(true)}
      >
        {flow.cta}
      </button>
      {open &&
        (surface ? (
          createPortal(
            <FlowPanel title={flow.name} close={close}>
              {player}
            </FlowPanel>,
            surface,
          )
        ) : (
          <Dialog title={flow.name} close={close}>
            {player}
          </Dialog>
        ))}
    </div>
  );
}

/** An open Flow beside (WhatsApp Web) or over (phone) the conversation. */
function FlowPanel({
  title,
  close,
  children,
}: {
  title: string;
  close: () => void;
  children: ReactNode;
}) {
  const panel = useRef<HTMLElement>(null);
  useEffect(() => {
    panel.current?.focus();
  }, []);
  return (
    <section
      ref={panel}
      className="flow-panel"
      role="dialog"
      aria-label={title}
      tabIndex={-1}
      onKeyDown={(event) => {
        if (event.key !== "Escape") return;
        event.stopPropagation();
        close();
      }}
    >
      {children}
    </section>
  );
}
