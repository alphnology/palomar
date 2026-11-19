import { useState } from "react";
import { Button } from "../../components/ui/Primitives";
import type { Flow } from "../../protocol";
import { useFlowDraft } from "./drafts";
import type { FlowDraft } from "./drafts";
import { FlowPlayer } from "./FlowPlayer";
import { readDefinition, examples } from "./runtime";
import { endpointSample } from "./sample";
import { sample } from "./sample";
import { Form } from "../../components/ui/Form";
const categories = [
  "SIGN_UP",
  "SIGN_IN",
  "APPOINTMENT_BOOKING",
  "LEAD_GENERATION",
  "CONTACT_US",
  "CUSTOMER_SUPPORT",
  "SURVEY",
  "OTHER",
];
export function FlowEditor({
  waba,
  flow,
  asset,
  loading,
  disabled,
  save,
}: {
  waba: string;
  flow?: Flow;
  asset: string | null;
  loading: boolean;
  disabled: boolean;
  save: (draft: FlowDraft) => Promise<boolean>;
}) {
  const [draft, setDraft, clear] = useFlowDraft(waba, flow?.id ?? "new");
  const [preview, setPreview] = useState(false);
  const value = draft ?? {
    name: flow?.name ?? "",
    categories: flow?.categories ?? ["SURVEY"],
    json: null,
    endpoint: flow?.endpoint_uri ?? "",
  };
  const raw = value.json ?? asset ?? (flow ? "" : sample);
  const locked = disabled || (!!flow && flow.status !== "DRAFT");
  async function submit() {
    const submitted = { ...value, json: raw };
    if (await save(submitted)) clear();
  }
  let player = null;
  if (preview) {
    try {
      const definition = readDefinition(raw);
      const first = definition.screens[0]!;
      player = (
        <FlowPlayer
          key={raw}
          definition={definition}
          start={first.id}
          data={examples(first)}
          complete={() => true}
        />
      );
    } catch (error) {
      player = (
        <p className="notice error" role="alert">
          {error instanceof Error
            ? error.message
            : "This definition cannot be previewed."}
        </p>
      );
    }
  }
  return (
    <section className="panel flow-editor">
      <h2>{flow ? flow.name : "Create a Flow"}</h2>
      {flow && (
        <p className="muted">
          {flow.id} · {flow.status.toLowerCase()}
        </p>
      )}
      <Form
        onSubmit={(e) => {
          e.preventDefault();
          void submit();
        }}
      >
        <label>
          Endpoint URL (optional)
          <input
            type="url"
            maxLength={2048}
            disabled={locked}
            value={value.endpoint ?? flow?.endpoint_uri ?? ""}
            onChange={(e) => setDraft({ ...value, endpoint: e.target.value })}
          />
        </label>
        <label>
          Flow name
          <input
            required
            maxLength={255}
            value={value.name}
            disabled={locked}
            onChange={(e) => setDraft({ ...value, name: e.target.value })}
          />
        </label>
        <fieldset className="flow-category-fieldset" disabled={locked}>
          <legend>Flow categories</legend>
          <div className="flow-categories">
            {categories.map((category) => (
              <label className="checkbox" key={category}>
                <input
                  type="checkbox"
                  checked={value.categories.includes(category)}
                  onChange={(e) =>
                    setDraft({
                      ...value,
                      categories: e.target.checked
                        ? [...value.categories, category]
                        : value.categories.filter((c) => c !== category),
                    })
                  }
                />
                {categoryLabel(category)}
              </label>
            ))}
          </div>
        </fieldset>
        <label>
          Flow JSON definition
          <textarea
            className="flow-json"
            spellCheck={false}
            rows={16}
            maxLength={262144}
            value={raw}
            disabled={locked || loading}
            onChange={(e) => setDraft({ ...value, json: e.target.value })}
          />
        </label>
        {loading && <p role="status">Loading the saved definition…</p>}
        <div className="template-actions">
          <Button
            variant="primary"
            disabled={locked || loading || !value.categories.length}
          >
            {flow ? "Save Flow draft" : "Create Flow"}
          </Button>
          <Button
            type="button"
            disabled={locked}
            onClick={() => setDraft({ ...value, json: sample })}
          >
            Use sample definition
          </Button>
          <Button
            type="button"
            disabled={locked}
            onClick={() => setDraft({ ...value, json: endpointSample })}
          >
            Use endpoint definition
          </Button>
          <Button
            type="button"
            disabled={!draft || disabled}
            onClick={() => setDraft(null)}
          >
            Discard Flow edits
          </Button>
        </div>
      </Form>
      {flow?.validation_errors.length ? (
        <div className="notice error" role="alert">
          <strong>
            Saved definition has {flow.validation_errors.length} validation
            errors
          </strong>
          <ul>
            {flow.validation_errors.map((error, index) => (
              <li key={index}>
                {error.message}
                {error.pointers?.map((pointer, i) => (
                  <code key={i}> {pointer.path}</code>
                ))}
                {error.line_start > 0 &&
                  ` (line ${error.line_start}, column ${error.column_start})`}
              </li>
            ))}
          </ul>
        </div>
      ) : null}
      {flow && flow.status !== "DRAFT" && (
        <p className="muted">
          Clone this saved Flow to make an editable draft.
        </p>
      )}
      <details
        className="disclosure"
        onToggle={(e) => setPreview(e.currentTarget.open)}
      >
        <summary>Local static preview</summary>
        <p className="muted">
          Preview only; completing this form sends no message. Supports static
          definitions up to 16 KiB with the common text and form components.
        </p>
        {player}
      </details>
    </section>
  );
}

/** Sentence case for Meta's category enum, e.g. `APPOINTMENT_BOOKING` → "Appointment booking". */
function categoryLabel(category: string): string {
  const words = category.toLowerCase().replaceAll("_", " ");
  return words.charAt(0).toUpperCase() + words.slice(1);
}
