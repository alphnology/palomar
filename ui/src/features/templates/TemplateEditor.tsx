import { Button } from "../../components/ui/Primitives";
import type { FormEvent } from "react";
import { useEffect, useRef, useState } from "react";
import type {
  HeaderFormat,
  ParameterFormat,
  Template,
  TemplateComponent,
} from "../../lib/protocol";
import { fields, templateComponents } from "./form";
import type { Fields } from "./form";
import { templatePreview } from "./preview";
import { useTemplateDraft } from "./drafts";
import { ButtonsEditor } from "./ButtonsEditor";
import { Form } from "../../components/ui/Form";
export function TemplateEditor({
  initial,
  wabaId,
  disabled,
  save,
  upload,
}: {
  initial?: Template;
  wabaId: string;
  disabled: boolean;
  // Runs Meta's Resumable Upload API steps and returns the file handle.
  upload: (file: File, signal: AbortSignal) => Promise<string>;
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
  const [uploading, setUploading] = useState(false);
  const [uploadError, setUploadError] = useState<string | null>(null);
  const activeUpload = useRef<AbortController | null>(null);
  // A completed upload merges into the template as it is then, not as it was.
  const latestInitial = useRef(initial);
  useEffect(() => {
    latestInitial.current = initial;
  }, [initial]);
  useEffect(() => {
    setUploading(false);
    setUploadError(null);
    return () => activeUpload.current?.abort();
  }, [wabaId, initial?.id]);
  async function uploadHeader(file: File) {
    activeUpload.current?.abort();
    const controller = new AbortController();
    activeUpload.current = controller;
    const { headerFormat, headerHandle } = value;
    setUploading(true);
    setUploadError(null);
    try {
      const handle = await upload(file, controller.signal);
      if (controller.signal.aborted) return;
      // Merge into the current draft: editing can continue during an upload.
      let applied = false;
      setDraft((draft) => {
        const latest = draft ?? fields(latestInitial.current);
        applied =
          latest.headerFormat === headerFormat &&
          latest.headerHandle === headerHandle;
        return applied ? { ...latest, headerHandle: handle } : draft;
      });
      if (!applied)
        setUploadError(
          "The header changed during the upload, so the file was not used. Upload it again.",
        );
    } catch (error) {
      if (controller.signal.aborted) return;
      setUploadError(
        error instanceof Error ? error.message : "The upload failed.",
      );
    } finally {
      if (!controller.signal.aborted) setUploading(false);
    }
  }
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
    <Form onSubmit={(event) => void submit(event)}>
      <div className="send-fields">
        <label>
          Template name
          <input
            required
            pattern="[a-z0-9_]+"
            data-pattern-error="Use lowercase letters, numbers and underscores."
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
            <option value="UTILITY">Utility</option>
            <option value="MARKETING">Marketing</option>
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
          Header type
          <select
            value={value.headerFormat}
            disabled={disabled}
            onChange={(event) =>
              change("headerFormat", event.target.value as HeaderFormat)
            }
          >
            <option value="TEXT">Text (optional)</option>
            <option value="IMAGE">Image</option>
            <option value="VIDEO">Video</option>
            <option value="DOCUMENT">Document</option>
            <option value="LOCATION">Location</option>
            <option value="PRODUCT">
              Catalog product (chosen when sending)
            </option>
          </select>
        </label>
        {value.headerFormat === "TEXT" && (
          <>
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
                onChange={(event) =>
                  change("headerExample", event.target.value)
                }
              />
            </label>
          </>
        )}
        {["IMAGE", "VIDEO", "DOCUMENT"].includes(value.headerFormat) && (
          <>
            <label>
              Header example file
              <input
                type="file"
                accept={
                  value.headerFormat === "IMAGE"
                    ? "image/jpeg,image/png"
                    : value.headerFormat === "VIDEO"
                      ? "video/mp4"
                      : "application/pdf"
                }
                disabled={disabled || uploading}
                onChange={(event) => {
                  const file = event.target.files?.[0];
                  if (file) void uploadHeader(file);
                }}
              />
            </label>
            <label>
              Header upload handle
              <input
                required
                maxLength={512}
                value={value.headerHandle}
                disabled={disabled || uploading}
                onChange={(event) => change("headerHandle", event.target.value)}
              />
            </label>
          </>
        )}
        {uploading && <p className="muted">Uploading the example file…</p>}
        {uploadError && (
          <p className="notice error" role="alert">
            {uploadError}
          </p>
        )}
        {value.headerFormat === "LOCATION" && (
          <p className="muted">
            The location is supplied each time the template is sent.
          </p>
        )}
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
      <div className="send-fields">
        <label>
          Special component
          <select
            value={value.special}
            disabled={disabled}
            onChange={(event) =>
              change("special", event.target.value as Fields["special"])
            }
          >
            <option value="none">None</option>
            <option value="call_permission_request">
              Call permission request (no buttons)
            </option>
            <option value="limited_time_offer">
              Limited-time offer (marketing, no footer)
            </option>
          </select>
        </label>
        {value.special === "limited_time_offer" && (
          <>
            <label>
              Offer text
              <input
                required
                maxLength={16}
                value={value.offerText}
                disabled={disabled}
                onChange={(event) => change("offerText", event.target.value)}
              />
            </label>
            <label className="checkbox-label">
              <input
                type="checkbox"
                checked={value.offerExpires}
                disabled={disabled}
                onChange={(event) =>
                  change("offerExpires", event.target.checked)
                }
              />
              Show the expiration timer
            </label>
          </>
        )}
      </div>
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
    </Form>
  );
}
