import { Button } from "../../components/ui/Primitives";
import type { FormEvent } from "react";
import type {
  ParameterFormat,
  Template,
  TemplateComponent,
} from "../../lib/protocol";
import { fields, templateComponents } from "./form";
import type { Fields } from "./form";
import { templatePreview } from "./preview";
import { useTemplateDraft } from "./drafts";
import { ButtonsEditor } from "./ButtonsEditor";
export function TemplateEditor({
  initial,
  wabaId,
  disabled,
  save,
}: {
  initial?: Template;
  wabaId: string;
  disabled: boolean;
  save: (value: {
    name: string;
    language: string;
    category: "MARKETING" | "UTILITY";
    parameter_format: ParameterFormat;
    components: TemplateComponent[];
  }) => Promise<boolean>;
}) {
  const [draft, setDraft, clearSubmittedDraft] = useTemplateDraft(
    wabaId,
    initial?.id ?? "new",
  );
  const value = draft ?? fields(initial);
  const named = value.parameterFormat === "NAMED";
  function change<K extends keyof Fields>(key: K, text: Fields[K]) {
    setDraft({ ...value, [key]: text });
  }
  async function submit(event: FormEvent) {
    event.preventDefault();
    if (
      await save({
        name: value.name,
        language: value.language,
        category: value.category,
        parameter_format: value.parameterFormat,
        components: templateComponents(value, initial?.components),
      })
    )
      clearSubmittedDraft();
  }
  return (
    <form onSubmit={(event) => void submit(event)}>
      <div className="send-fields">
        <label>
          Template name
          <input
            required
            pattern="[a-z0-9_]+"
            maxLength={512}
            value={value.name}
            disabled={disabled || !!initial}
            onChange={(event) => change("name", event.target.value)}
          />
        </label>
        <label>
          Language
          <input
            required
            value={value.language}
            maxLength={6}
            disabled={disabled || !!initial}
            onChange={(event) => change("language", event.target.value)}
          />
        </label>
        <label>
          Category
          <select
            value={value.category}
            disabled={disabled}
            onChange={(event) =>
              change("category", event.target.value as Fields["category"])
            }
          >
            <option>UTILITY</option>
            <option>MARKETING</option>
          </select>
        </label>
        <label>
          Variable format
          <select
            value={value.parameterFormat}
            disabled={disabled}
            onChange={(event) =>
              change("parameterFormat", event.target.value as ParameterFormat)
            }
          >
            <option value="POSITIONAL">Positional, such as {"{{1}}"}</option>
            <option value="NAMED">Named, such as {"{{first_name}}"}</option>
          </select>
        </label>
        <label>
          Optional text header
          <input
            value={value.header}
            maxLength={60}
            disabled={disabled}
            onChange={(event) => change("header", event.target.value)}
          />
        </label>
        <label>
          {named ? (
            "Header variable example"
          ) : (
            <>Header example for {"{{1}}"}</>
          )}
          <input
            value={value.headerExample}
            maxLength={256}
            disabled={disabled}
            onChange={(event) => change("headerExample", event.target.value)}
          />
        </label>
        <label>
          Optional footer
          <input
            value={value.footer}
            maxLength={60}
            disabled={disabled}
            onChange={(event) => change("footer", event.target.value)}
          />
        </label>
      </div>
      <label>
        Body
        <textarea
          required
          value={value.body}
          maxLength={1024}
          disabled={disabled}
          onChange={(event) => change("body", event.target.value)}
        />
      </label>
      <label>
        Body examples (one value per line, in variable order)
        <textarea
          maxLength={32768}
          value={value.bodyExamples}
          disabled={disabled}
          onChange={(event) => change("bodyExamples", event.target.value)}
        />
      </label>
      <p className="muted">
        {named ? (
          <>
            Name each variable once with lowercase letters and underscores, such
            as {"{{first_name}}"}. Give body examples in the order the variables
            first appear.
          </>
        ) : (
          <>
            Use consecutive numbered variables such as {"{{1}}"} and {"{{2}}"}.
          </>
        )}{" "}
        Variable components require examples. Editing replaces all components
        and submits them for review.
      </p>
      <ButtonsEditor
        buttons={value.buttons}
        disabled={disabled}
        change={(buttons) => change("buttons", buttons)}
      />
      <div className="template-preview-field">
        <span className="field-label">Preview</span>
        <p className="template-preview" aria-label="Template body preview">
          {value.body.trim() ? (
            templatePreview(
              value.body,
              value.bodyExamples ? value.bodyExamples.split("\n") : [],
              value.parameterFormat,
            )
          ) : (
            <span className="muted">
              The body preview appears here as you type.
            </span>
          )}
        </p>
      </div>
      <div className="template-actions">
        <Button variant="primary" disabled={disabled || (!!initial && !draft)}>
          {initial ? "Submit edit for review" : "Create template"}
        </Button>
        <Button
          type="button"
          disabled={disabled || !draft}
          onClick={() => setDraft(null)}
        >
          Discard template edits
        </Button>
      </div>
    </form>
  );
}
