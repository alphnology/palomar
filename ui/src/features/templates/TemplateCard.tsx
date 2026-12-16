import { Button, ConfirmButton } from "../../components/ui/Primitives";
import type { Template, TemplateStatus } from "../../lib/protocol";
import { TemplateEditor } from "./TemplateEditor";
import { exampleValues, templatePreview } from "./preview";
import { buttonLabel, templateButtons } from "./TemplateSender";
import { authenticationText } from "./authentication";
export type Run = (
  path: string,
  method: string,
  body?: unknown,
) => Promise<boolean>;
export function TemplateCard({
  template,
  waba,
  disabled,
  run,
  upload,
}: {
  template: Template;
  waba: string;
  disabled: boolean;
  run: Run;
  upload: (file: File, signal: AbortSignal) => Promise<string>;
}) {
  const body = template.components.find(
    (component) => component.type === "BODY",
  );
  const header = template.components.find(
    (component) => component.type === "HEADER",
  );
  const footer = template.components.find(
    (component) => component.type === "FOOTER",
  );
  function review(status: TemplateStatus) {
    return run(`/_palomar/templates/${template.id}/review`, "POST", {
      status,
    });
  }
  const preset = authenticationText(template);
  const deletion = new URLSearchParams({
    name: template.name,
    hsm_id: template.id,
  });
  return (
    <article className="template-card">
      <h3>
        {template.name} <span className="tag">{template.status}</span>
      </h3>
      <p className="muted">
        {template.language} · {template.category} · <code>{template.id}</code>
      </p>
      {preset ? (
        <div
          className="template-preview"
          role="group"
          aria-label={`${template.name} preview`}
        >
          <p>{preset.body}</p>
          {preset.footer && (
            <small className="template-preview-footer">{preset.footer}</small>
          )}
          <ul className="template-preview-buttons">
            <li>{preset.button}</li>
          </ul>
        </div>
      ) : (
        <div
          className="template-preview"
          role="group"
          aria-label={`${template.name} preview`}
        >
          {header?.type === "HEADER" && (
            <strong className="template-preview-header">
              {header.format === "TEXT"
                ? templatePreview(
                    header.text ?? "",
                    exampleValues(header, template.parameter_format),
                    template.parameter_format,
                  )
                : `${header.format.toLowerCase()} header`}
            </strong>
          )}
          <p>
            {templatePreview(
              body?.text ?? "",
              exampleValues(body, template.parameter_format),
              template.parameter_format,
            )}
          </p>
          {footer && (
            <small className="template-preview-footer">{footer.text}</small>
          )}
          {templateButtons(template).length > 0 && (
            <ul className="template-preview-buttons">
              {templateButtons(template).map((button, index) => (
                <li key={index}>{buttonLabel(button)}</li>
              ))}
            </ul>
          )}
        </div>
      )}
      {template.rejected_reason && (
        <p className="notice error">{template.rejected_reason}</p>
      )}
      {preset ? (
        <p className="muted">
          Authentication templates use Meta's preset text. Change their options
          through the Graph API or bulk upsert.
        </p>
      ) : (
        <details className="disclosure">
          <summary>Edit components</summary>
          <TemplateEditor
            wabaId={waba}
            initial={template}
            disabled={disabled}
            upload={upload}
            save={(value) =>
              run(`/v26.0/${template.id}`, "POST", {
                category: value.category,
                parameter_format: value.parameter_format,
                components: value.components,
              })
            }
          />
        </details>
      )}
      <div className="template-actions">
        {template.status === "PAUSED" && (
          <Button
            disabled={disabled}
            onClick={() =>
              void run(`/v26.0/${template.id}/unpause`, "POST", {})
            }
          >
            Unpause
          </Button>
        )}
        {(template.status === "APPROVED" ||
          template.status === "REJECTED" ||
          template.status === "ARCHIVED") && (
          <Button
            disabled={disabled}
            onClick={() =>
              void run(
                `/v26.0/${template.waba_id}/message_templates/${
                  template.status === "ARCHIVED" ? "unarchive" : "archive"
                }`,
                "POST",
                { hsm_ids: [template.id] },
              )
            }
          >
            {template.status === "ARCHIVED" ? "Unarchive" : "Archive"}
          </Button>
        )}
        <Button
          disabled={disabled || template.status === "APPROVED"}
          onClick={() => void review("APPROVED")}
        >
          Approve
        </Button>
        <Button
          disabled={disabled || template.status === "REJECTED"}
          onClick={() => void review("REJECTED")}
        >
          Reject
        </Button>
        <Button
          disabled={disabled || template.status === "PAUSED"}
          onClick={() => void review("PAUSED")}
        >
          Pause
        </Button>
        <Button
          disabled={disabled || template.status === "DISABLED"}
          onClick={() => void review("DISABLED")}
        >
          Disable
        </Button>
        <ConfirmButton
          disabled={disabled}
          aria-label={`Delete ${template.name} ${template.language}`}
          title="Delete template language?"
          description={`Delete the ${template.language} version of ${template.name}? Sends that use it will fail.`}
          confirmLabel="Delete language"
          cancelLabel="Keep template"
          onConfirm={() =>
            run(`/v26.0/${waba}/message_templates?${deletion}`, "DELETE")
          }
        >
          Delete this language
        </ConfirmButton>
      </div>
    </article>
  );
}
