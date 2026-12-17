import { useEffect, useMemo, useState } from "react";
import { Button } from "../../components/ui/Primitives";
import { request, readJson } from "../../lib/api/client";
import { object } from "../../lib/protocol/flows";
import { messageFlow } from "../../lib/protocol/messages";
import type { Message } from "../../protocol";
import { FlowScreenForm } from "./FlowPlayer";
import { FlowSheet } from "./FlowSheet";
import { checkForm, initialForm } from "./runtime";
import type { Values } from "./runtime";
interface View {
  session: string | null;
  revision: number;
  step: number;
  complete: boolean;
  back: boolean;
  // The Flow finished but its completion was not delivered; submit sends it.
  completion_pending: boolean;
  frame: { screen: string; data: Values; form: Values } | null;
}
// One open per invitation: a remount (React's development double effect) reuses the
// request in flight instead of colliding with its pending server step. The request
// is aborted once no mounted player uses it, so closing a dialog cancels it.
interface Opening {
  reply: Promise<unknown>;
  controller: AbortController;
  users: number;
}
const opening = new Map<string, Opening>();
function shareOpen(id: string, post: (abort: AbortSignal) => Promise<unknown>) {
  let entry = opening.get(id);
  if (!entry) {
    const controller = new AbortController();
    const created: Opening = {
      controller,
      users: 0,
      reply: post(controller.signal).finally(() => {
        if (opening.get(id) === created) opening.delete(id);
      }),
    };
    entry = created;
    opening.set(id, entry);
  }
  entry.users += 1;
  return entry;
}
function releaseOpen(id: string, entry: Opening) {
  entry.users -= 1;
  // Deferred so an immediate remount can still reuse the request.
  setTimeout(() => {
    if (entry.users > 0) return;
    entry.controller.abort();
    if (opening.get(id) === entry) opening.delete(id);
  }, 0);
}
function view(value: unknown): View {
  if (!object(value) || !object(value.data))
    throw new Error("Invalid Flow response.");
  const data = value.data;
  if (
    !(
      typeof data.session === "string" ||
      (data.complete === true && data.session === null)
    ) ||
    !Number.isSafeInteger(data.revision) ||
    !Number.isSafeInteger(data.step) ||
    typeof data.complete !== "boolean" ||
    typeof data.back !== "boolean" ||
    typeof data.completion_pending !== "boolean" ||
    !(
      data.frame === null ||
      (object(data.frame) &&
        typeof data.frame.screen === "string" &&
        object(data.frame.data) &&
        object(data.frame.form))
    )
  )
    throw new Error("Invalid Flow form state.");
  return data as unknown as View;
}
export function EndpointPlayer({
  message,
  disabled,
  close,
  business,
}: {
  message: Message;
  disabled: boolean;
  close: () => void;
  business?: string;
}) {
  const [state, setState] = useState<View | null>(null),
    [form, setForm] = useState<Values>({}),
    [error, setError] = useState<string | null>(null),
    [pending, setPending] = useState(false),
    // Meta shows an endpoint's error_message once, like a snackbar.
    [notice, setNotice] = useState<string | null>(null);
  const scope = useMemo(
    () => ({ controller: new AbortController() }),
    [message.id],
  );
  async function call(action: "open" | "submit" | "back", revision?: number) {
    const signal = scope.controller.signal;
    setPending(true);
    setError(null);
    try {
      const post = (abort?: AbortSignal) =>
        request(`/_palomar/flow-messages/${encodeURIComponent(message.id)}`, {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          ...(abort ? { signal: abort } : {}),
          body: JSON.stringify({
            phone_number_id: message.phone_number_id,
            wa_id: message.wa_id,
            action,
            ...(revision !== undefined
              ? { revision, session: state?.session }
              : {}),
            ...(action === "submit" ? { form } : {}),
          }),
        }).then(readJson);
      let reply: Promise<unknown>;
      if (action === "open" && revision === undefined) {
        const entry = shareOpen(message.id, post);
        signal.addEventListener("abort", () => releaseOpen(message.id, entry), {
          once: true,
        });
        reply = entry.reply;
      } else reply = post(signal);
      const result = view(await reply);
      if (signal.aborted) return;
      if (result.complete) {
        close();
        return;
      }
      if (result.completion_pending) {
        setState(result);
        return;
      }
      const screen = messageFlow(message)!.definition.screens.find(
        (s) => s.id === result.frame?.screen,
      );
      if (!screen || !result.frame)
        throw new Error("Endpoint returned an unavailable Flow screen.");
      const values = {
        ...initialForm(screen, result.frame.data),
        ...result.frame.form,
      };
      setState(result);
      setForm(values);
      setNotice(
        typeof result.frame.data.error_message === "string"
          ? result.frame.data.error_message
          : null,
      );
    } catch (error) {
      if (!signal.aborted)
        setError(
          error instanceof Error
            ? error.message
            : "Could not continue this Flow.",
        );
    } finally {
      if (!signal.aborted) setPending(false);
    }
  }
  useEffect(() => {
    if (scope.controller.signal.aborted)
      scope.controller = new AbortController();
    const controller = scope.controller;
    void call("open");
    return () => controller.abort();
    // View ownership is the immutable invitation; state changes must not reopen it.
  }, [scope]);
  if (state?.completion_pending)
    return (
      <FlowSheet close={close}>
        <div className="flow-sheet-body">
          <p className="notice">
            This Flow finished, but its completion was not delivered.
          </p>
          {error && (
            <p role="alert" className="notice error">
              {error}
            </p>
          )}
          <Button
            disabled={pending || disabled}
            onClick={() => void call("submit", state.revision)}
          >
            Send completion
          </Button>
        </div>
      </FlowSheet>
    );
  const screen = messageFlow(message)!.definition.screens.find(
    (s) => s.id === state?.frame?.screen,
  );
  // WhatsApp shows an empty panel while the endpoint answers INIT.
  if (!screen || !state?.frame)
    return (
      <FlowSheet close={close} busy={pending}>
        {error && (
          <div className="flow-sheet-body">
            <p role="alert" className="notice error">
              {error}
            </p>
            <Button
              disabled={pending || disabled}
              onClick={() => void call("open")}
            >
              Reload Flow
            </Button>
          </div>
        )}
      </FlowSheet>
    );
  const frame = state.frame;
  return (
    <FlowScreenForm
      screen={screen}
      data={frame.data}
      form={form}
      step={state.step}
      total={message.flow!.definition.screens.length}
      locked={disabled || pending}
      busy={pending}
      error={error ?? notice}
      update={(name, value) => {
        setNotice(null);
        setForm((p) => ({ ...p, [name]: value }));
      }}
      next={async () => {
        try {
          const problem = checkForm(screen, frame.data, form);
          if (problem) throw new Error(problem);
          await call("submit", state.revision);
        } catch (error) {
          setError(
            error instanceof Error ? error.message : "Check the form fields.",
          );
        }
      }}
      back={state.back ? () => void call("back", state.revision) : undefined}
      close={close}
      business={business}
    />
  );
}
