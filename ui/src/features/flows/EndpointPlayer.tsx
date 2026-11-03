import { useEffect, useMemo, useState } from "react";
import { Button } from "../../components/ui/Primitives";
import { request, readJson } from "../../lib/api/client";
import { object } from "../../lib/protocol/flows";
import type { Message } from "../../protocol";
import { FlowScreenForm } from "./FlowPlayer";
import { checkForm, initialForm } from "./runtime";
import type { Values } from "./runtime";
interface View {
  session: string | null;
  revision: number;
  step: number;
  complete: boolean;
  back: boolean;
  frame: { screen: string; data: Values; form: Values } | null;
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
}: {
  message: Message;
  disabled: boolean;
  close: () => void;
}) {
  const [state, setState] = useState<View | null>(null),
    [form, setForm] = useState<Values>({}),
    [error, setError] = useState<string | null>(null),
    [pending, setPending] = useState(false);
  const scope = useMemo(
    () => ({ controller: new AbortController() }),
    [message.id],
  );
  async function call(action: "open" | "submit" | "back", revision?: number) {
    const signal = scope.controller.signal;
    setPending(true);
    setError(null);
    try {
      const result = view(
        await readJson(
          await request(
            `/_palomar/flow-messages/${encodeURIComponent(message.id)}`,
            {
              method: "POST",
              headers: { "Content-Type": "application/json" },
              signal,
              body: JSON.stringify({
                phone_number_id: message.phone_number_id,
                wa_id: message.wa_id,
                action,
                ...(revision !== undefined
                  ? { revision, session: state?.session }
                  : {}),
                ...(action === "submit" ? { form } : {}),
              }),
            },
          ),
        ),
      );
      if (signal.aborted) return;
      if (result.complete) {
        close();
        return;
      }
      const screen = message.flow!.definition.screens.find(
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
  const screen = message.flow!.definition.screens.find(
    (s) => s.id === state?.frame?.screen,
  );
  if (!screen || !state?.frame)
    return (
      <div>
        {pending && <p role="status">Opening Flow…</p>}
        {error && (
          <p role="alert" className="notice error">
            {error}
          </p>
        )}
        <Button
          disabled={pending || disabled}
          onClick={() => void call("open")}
        >
          Reload Flow
        </Button>
      </div>
    );
  const frame = state.frame;
  return (
    <>
      <FlowScreenForm
        screen={screen}
        data={frame.data}
        form={form}
        step={state.step}
        locked={disabled || pending}
        error={
          error ??
          (typeof frame.data.error_message === "string"
            ? frame.data.error_message
            : null)
        }
        update={(name, value) => setForm((p) => ({ ...p, [name]: value }))}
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
      />
      {error && (
        <Button
          disabled={pending || disabled}
          onClick={() => void call("open")}
        >
          Reload Flow
        </Button>
      )}
      {pending && <p role="status">Updating Flow…</p>}
    </>
  );
}
