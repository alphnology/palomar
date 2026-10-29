import { WebhookFieldTable } from "./WebhookFieldTable";
import { useEffect, useState } from "react";
import { Button } from "../../components/ui/Primitives";
import type { Snapshot } from "../../protocol";
import { loadFields, saveFields } from "./api";
import type { WebhookField } from "./api";
import { WebhookTestDialog } from "./WebhookTestDialog";
export function WebhookFields({
  state,
  connected,
}: {
  state: Snapshot | null;
  connected: boolean;
}) {
  const [catalog, setCatalog] = useState<WebhookField[]>([]);
  const [filter, setFilter] = useState("");
  const [draft, setDraft] = useState<
    Record<string, { subscribed: boolean; version: string }>
  >({});
  const [selected, setSelected] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [issue, setIssue] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [committed, setCommitted] = useState<{
    draft: string;
    fields: string[];
    versions: Record<string, string>;
  } | null>(null);
  const [revision, setRevision] = useState(0);
  useEffect(() => {
    const controller = new AbortController();
    void loadFields(controller.signal)
      .then((fields) => {
        if (!controller.signal.aborted) setCatalog(fields);
      })
      .catch((error: unknown) => {
        if (!controller.signal.aborted)
          setIssue(
            error instanceof Error
              ? error.message
              : "Could not load webhook fields.",
          );
      });
    return () => controller.abort();
  }, [revision]);
  const subscriptions = state?.data.subscriptions;
  useEffect(() => {
    if (
      committed &&
      subscriptions &&
      committed.fields.length === subscriptions.fields.length &&
      committed.fields.every(
        (field) =>
          subscriptions.fields.includes(field) &&
          (subscriptions.versions?.[field] ??
            catalog.find((entry) => entry.name === field)?.versions[0]) ===
            committed.versions[field],
      )
    ) {
      if (JSON.stringify(draft) === committed.draft) setDraft({});
      setCommitted(null);
    }
  }, [committed, subscriptions, draft, catalog]);
  const value = (field: WebhookField) =>
    draft[field.name] ?? {
      subscribed: subscriptions?.fields.includes(field.name) ?? false,
      version: subscriptions?.versions?.[field.name] ?? field.versions[0]!,
    };
  const test = catalog.find((field) => field.name === selected);
  async function save() {
    setBusy(true);
    setIssue(null);
    setNotice(null);
    const fields = catalog.filter((field) => value(field).subscribed);
    try {
      const payload = {
        fields: fields.map((field) => field.name),
        versions: Object.fromEntries(
          fields.map((field) => [field.name, value(field).version]),
        ),
      };
      await saveFields(payload);
      setCommitted({ ...payload, draft: JSON.stringify(draft) });
      // Keep committed selections until the authoritative SSE update arrives.
      setNotice("App-wide webhook field settings saved.");
    } catch (error) {
      setIssue(
        error instanceof Error
          ? error.message
          : "Could not save webhook fields.",
      );
    } finally {
      setBusy(false);
    }
  }
  return (
    <section className="panel webhook-fields">
      <div className="panel-heading">
        <div>
          <h2>Webhook fields</h2>
          <p className="muted">
            App-wide subscriptions apply to all WABAs. Test events use the
            account selected above.
          </p>
        </div>
        <span className="tag">APP-WIDE</span>
      </div>
      <label>
        Filter webhook fields
        <input
          value={filter}
          onChange={(event) => setFilter(event.target.value)}
          placeholder="Search fields"
        />
      </label>
      {issue && (
        <p className="notice error" role="alert">
          {issue}{" "}
          <Button
            onClick={() => {
              setIssue(null);
              setRevision((value) => value + 1);
            }}
          >
            Reload catalog
          </Button>
        </p>
      )}
      {notice && (
        <p className="notice success" role="status">
          {notice}
        </p>
      )}
      {!catalog.length ? (
        <p role="status">Loading webhook field catalog…</p>
      ) : (
        <WebhookFieldTable
          catalog={catalog}
          filter={filter}
          value={value}
          disabled={busy || !connected}
          edit={(name, next) =>
            setDraft((draft) => ({ ...draft, [name]: next }))
          }
          test={setSelected}
        />
      )}
      <div className="send-footer">
        <Button
          variant="primary"
          disabled={
            busy || !connected || !catalog.length || !Object.keys(draft).length
          }
          onClick={() => void save()}
        >
          {busy ? "Saving…" : "Save field settings"}
        </Button>
        <Button
          disabled={busy || !Object.keys(draft).length}
          onClick={() => {
            setDraft({});
            setNotice(null);
          }}
        >
          Discard field edits
        </Button>
      </div>
      <p className="muted">
        Only tested payload versions are offered. Fields marked Not implemented
        can be subscribed, but produce no events or tests yet.
      </p>
      {test && state && (
        <WebhookTestDialog
          key={`${state.data.waba_id}:${test.name}`}
          field={test}
          version={value(test).version}
          state={state}
          connected={connected}
          close={() => setSelected(null)}
        />
      )}
    </section>
  );
}
