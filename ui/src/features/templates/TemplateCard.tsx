import { Button } from "../../components/ui/Primitives";
import type { Template, TemplateStatus } from "../../lib/protocol";
import { TemplateEditor } from "./TemplateEditor";
import { templatePreview } from "./preview";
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
}: {
  template: Template;
  waba: string;
  disabled: boolean;
  run: Run;
}) {
  const body = template.components.find(
    (component) => component.type === "BODY",
  );
  const examples = body?.example?.body_text[0] ?? [];
  const header = template.components.find(
    (component) => component.type === "HEADER",
  );
  const footer = template.components.find(
    (component) => component.type === "FOOTER",
  );
  function review(status: TemplateStatus) {
    return run(`/_emulator/templates/${template.id}/review`, "POST", {
      status,
    });
  }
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
      <div
        className="template-preview"
        role="group"
        aria-label={`${template.name} preview`}
      >
        {header && (
          <strong className="template-preview-header">
            {templatePreview(
              header.text,
              header.type === "HEADER"
                ? (header.example?.header_text ?? [])
                : [],
            )}
          </strong>
        )}
        <p>{templatePreview(body?.text ?? "", examples)}</p>
        {footer && (
          <small className="template-preview-footer">{footer.text}</small>
        )}
      </div>
      {template.rejected_reason && (
        <p className="notice error">{template.rejected_reason}</p>
      )}
      <details className="disclosure">
        <summary>Edit text components</summary>
        <TemplateEditor
          wabaId={waba}
          initial={template}
          disabled={disabled}
          save={(value) =>
            run(`/v26.0/${template.id}`, "POST", {
              category: value.category,
              components: value.components,
            })
          }
        />
      </details>
      <div className="template-actions">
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
        <Button
          disabled={disabled}
          aria-label={`Delete ${template.name} ${template.language}`}
          onClick={() =>
            void run(`/v26.0/${waba}/message_templates?${deletion}`, "DELETE")
          }
        >
          Delete this language
        </Button>
      </div>
    </article>
  );
}
