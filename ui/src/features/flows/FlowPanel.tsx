import { TokenField } from "../../components/ui/TokenField";
import { useEffect, useMemo, useState } from "react";
import { Button, Dialog } from "../../components/ui/Primitives";
import { request, readJson } from "../../lib/api/client";
import { resultId } from "../../lib/api/messages";
import { useCredential } from "../../state/credentials";
import type { Snapshot } from "../../protocol";
import type { FlowDraft } from "./drafts";
import { FlowEditor } from "./FlowEditor";
import { FlowKeys } from "./FlowKeys";
import { FlowSender } from "./FlowSender";
import { Form } from "../../components/ui/Form";
type Origin = "panel" | "keys" | "editor" | "lifecycle" | "send";

export function FlowPanel({
  state,
  connected,
}: {
  state: Snapshot;
  connected: boolean;
}) {
  const waba = state.data.waba_id;
  const [token] = useCredential(waba);
  const [selected, setSelected] = useState("new"),
    [asset, setAsset] = useState<string | null>(null),
    [loading, setLoading] = useState(false),
    [pending, setPending] = useState(false),
    [error, setError] = useState<string | null>(null),
    [notice, setNotice] = useState<string | null>(null),
    [confirm, setConfirm] = useState<"publish" | "deprecate" | "delete" | null>(
      null,
    ),
    [cloneName, setCloneName] = useState(""),
    // Results render beside the section whose control produced them.
    [origin, setOrigin] = useState<Origin>("panel");
  const scope = useMemo(
    () => ({ controller: new AbortController() }),
    [waba, token],
  );
  useEffect(() => {
    // StrictMode replays effects during development; each setup needs a live scope.
    if (scope.controller.signal.aborted)
      scope.controller = new AbortController();
    const controller = scope.controller;
    setPending(false);
    setError(null);
    setNotice(null);
    return () => controller.abort();
  }, [scope]);
  const flows = Object.values(state.data.flows ?? {});
  const flow = flows.find((f) => f.id === selected);
  useEffect(() => {
    setAsset(null);
    setLoading(false);
    if (!flow || flow.asset_bytes === null) return;
    const controller = new AbortController();
    setLoading(true);
    void request(`/_palomar/flows/${flow.id}/asset`, {
      headers: { Authorization: `Bearer ${token}` },
      signal: AbortSignal.any([controller.signal, scope.controller.signal]),
    })
      .then((r) => r.text())
      .then((text) => {
        if (!controller.signal.aborted && !scope.controller.signal.aborted)
          setAsset(text);
      })
      .catch((error) => {
        if (!controller.signal.aborted && !scope.controller.signal.aborted) {
          setOrigin("panel");
          setError(
            error instanceof Error
              ? error.message
              : "Could not load Flow definition.",
          );
        }
      })
      .finally(() => {
        if (!controller.signal.aborted && !scope.controller.signal.aborted)
          setLoading(false);
      });
    return () => controller.abort();
    // Live snapshots rebuild Flow objects; refetch only when the definition changes.
  }, [
    flow?.id,
    flow?.updated_at,
    flow?.asset_revision,
    flow?.asset_bytes,
    token,
    scope,
  ]);
  async function api(path: string, method: string, body?: unknown) {
    return readJson(
      await request(path, {
        method,
        headers: {
          Authorization: `Bearer ${token}`,
          ...(body instanceof FormData
            ? {}
            : { "Content-Type": "application/json" }),
        },
        ...(body === undefined
          ? {}
          : { body: body instanceof FormData ? body : JSON.stringify(body) }),
        signal: scope.controller.signal,
      }),
    );
  }
  async function run(
    work: () => Promise<unknown>,
    message: string,
    from: Origin,
  ) {
    setOrigin(from);
    setPending(true);
    setError(null);
    setNotice(null);
    try {
      await work();
      if (scope.controller.signal.aborted) return false;
      setNotice(message);
      return true;
    } catch (error) {
      if (!scope.controller.signal.aborted)
        setError(
          error instanceof Error
            ? error.message
            : "Could not reach the emulator.",
        );
      return false;
    } finally {
      if (!scope.controller.signal.aborted) setPending(false);
    }
  }
  async function save(draft: FlowDraft) {
    return run(
      async () => {
        if (new TextEncoder().encode(draft.json ?? "").length > 262144)
          throw new Error("Flow JSON exceeds 256 KiB.");
        if (flow) {
          await api(`/v26.0/${flow.id}`, "POST", {
            name: draft.name,
            categories: draft.categories,
            ...(draft.endpoint !== undefined &&
            draft.endpoint !== (flow.endpoint_uri ?? "")
              ? { endpoint_uri: draft.endpoint }
              : {}),
          });
          const body = new FormData();
          body.set("name", "flow.json");
          body.set("asset_type", "FLOW_JSON");
          body.set(
            "file",
            new Blob([draft.json ?? ""], { type: "application/json" }),
            "flow.json",
          );
          await api(`/v26.0/${flow.id}/assets`, "POST", body);
        } else {
          const id = resultId(
            await api(`/v26.0/${waba}/flows`, "POST", {
              name: draft.name,
              categories: draft.categories,
              flow_json: draft.json,
              ...(draft.endpoint ? { endpoint_uri: draft.endpoint } : {}),
            }),
          );
          // Select the new Flow so publishing and sending are the next step.
          if (id && !scope.controller.signal.aborted) setSelected(id);
        }
      },
      flow
        ? "Flow draft saved. Check validation errors before publishing."
        : "Flow created and selected. Publish it to send it.",
      "editor",
    );
  }
  const disabled = !connected || pending;
  const feedback = (from: Origin) =>
    origin === from && (
      <>
        {/* While the dialog is open its own copy of the error is the visible one. */}
        {error && !confirm && (
          <p className="notice error" role="alert">
            {error}
          </p>
        )}
        {notice && (
          <p className="notice success" role="status">
            {notice}
          </p>
        )}
      </>
    );
  return (
    <>
      <section className="panel">
        <h2>WhatsApp Flows</h2>
        <p className="muted">
          Flows are forms people fill in inside the chat. Build one here, try it
          in the simulator, then publish it. Flows with an endpoint talk to your
          server over an encrypted exchange.
        </p>
        <TokenField waba={waba} disabled={pending} />
        <label>
          Flow to edit
          <select
            value={selected}
            disabled={disabled}
            onChange={(e) => {
              setSelected(e.target.value);
              setError(null);
              setNotice(null);
              setOrigin("panel");
            }}
          >
            <option value="new">
              {flows.length === 0 ? "New Flow (none yet)" : "New Flow"}
            </option>
            {flows.map((f) => (
              <option key={f.id} value={f.id}>
                {f.name} · {f.status}
              </option>
            ))}
          </select>
        </label>
        {selected !== "new" && !flow && (
          <p role="status">
            Waiting for this Flow in the live account view. Choose another Flow
            if it was deleted.
          </p>
        )}
        {feedback("panel")}
      </section>
      <FlowKeys
        state={state}
        token={token}
        disabled={disabled}
        save={(phone, key) =>
          run(
            () =>
              api(`/v26.0/${phone}/whatsapp_business_encryption`, "POST", {
                business_public_key: key,
              }),
            "Public key registered.",
            "keys",
          )
        }
      />
      {feedback("keys")}
      {(selected === "new" || flow) && (
        <FlowEditor
          key={selected}
          waba={waba}
          flow={flow}
          asset={asset}
          loading={
            loading || (!!flow && flow.asset_bytes !== null && asset === null)
          }
          disabled={disabled}
          save={save}
        />
      )}
      {feedback("editor")}
      {flow && (
        <>
          <section className="panel">
            <h2>Flow lifecycle</h2>
            <div className="template-actions">
              {flow.status === "DRAFT" && (
                <Button
                  disabled={
                    disabled ||
                    loading ||
                    flow.asset_bytes === null ||
                    flow.validation_errors.length > 0
                  }
                  onClick={() => setConfirm("publish")}
                >
                  Publish Flow
                </Button>
              )}
              {flow.status === "PUBLISHED" && (
                <Button
                  disabled={disabled}
                  onClick={() => setConfirm("deprecate")}
                >
                  Deprecate Flow
                </Button>
              )}
              {flow.status === "DRAFT" && (
                <Button
                  disabled={disabled}
                  onClick={() => setConfirm("delete")}
                >
                  Delete Flow
                </Button>
              )}
            </div>
            <Form
              onSubmit={(e) => {
                e.preventDefault();
                void run(
                  async () => {
                    const result = await api(`/v26.0/${waba}/flows`, "POST", {
                      name: cloneName,
                      categories: flow.categories,
                      clone_flow_id: flow.id,
                    });
                    if (!scope.controller.signal.aborted) {
                      const id = resultId(result);
                      if (id) setSelected(id);
                      setCloneName("");
                    }
                  },
                  "Flow cloned as an editable draft.",
                  "lifecycle",
                );
              }}
            >
              <label>
                Cloned Flow name
                <input
                  required
                  maxLength={255}
                  value={cloneName}
                  disabled={disabled}
                  onChange={(e) => setCloneName(e.target.value)}
                />
              </label>
              <Button disabled={disabled}>Clone saved Flow</Button>
            </Form>
            {feedback("lifecycle")}
          </section>
          <FlowSender
            key={flow.id}
            flow={flow}
            asset={asset}
            state={state}
            disabled={disabled || loading}
            send={(phone, payload) =>
              run(
                () => api(`/v26.0/${phone}/messages`, "POST", payload),
                "Flow message accepted. Open it in the simulator after delivery.",
                "send",
              )
            }
          />
          {feedback("send")}
        </>
      )}
      {confirm && flow && (
        <Dialog
          title={`${confirm[0]!.toUpperCase() + confirm.slice(1)} ${flow.name}?`}
          close={() => {
            if (!pending) setConfirm(null);
          }}
        >
          <p>
            {confirm === "publish"
              ? "Publishing locks this saved definition. Clone it for future edits."
              : confirm === "delete"
                ? "This removes the saved draft and its definition."
                : "Deprecated Flows cannot be sent again."}{" "}
            Accepted messages keep their frozen definitions.
          </p>
          {/* A modal makes the page inert, so a failure must show in here. */}
          {error && (
            <p className="notice error" role="alert">
              {error}
            </p>
          )}
          <div className="dialog-actions">
            <Button
              autoFocus
              disabled={pending}
              onClick={() => {
                setConfirm(null);
                setError(null);
              }}
            >
              Cancel
            </Button>
            <Button
              variant={confirm === "publish" ? "primary" : "danger"}
              disabled={disabled}
              onClick={() => {
                void run(
                  () =>
                    api(
                      `/v26.0/${flow.id}${confirm === "delete" ? "" : `/${confirm}`}`,
                      confirm === "delete" ? "DELETE" : "POST",
                    ),
                  `Flow ${confirm === "delete" ? "deleted" : confirm === "publish" ? "published" : "deprecated"}.`,
                  // A deleted Flow takes its lifecycle section with it.
                  confirm === "delete" ? "panel" : "lifecycle",
                ).then((ok) => {
                  if (ok && !scope.controller.signal.aborted) {
                    setConfirm(null);
                    if (confirm === "delete") setSelected("new");
                  }
                });
              }}
            >
              Confirm {confirm}
            </Button>
          </div>
        </Dialog>
      )}
    </>
  );
}
