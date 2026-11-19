import { useEffect, useId, useRef, useState } from "react";
import type { ComponentProps, DragEvent, ReactNode } from "react";
export function Card({
  title,
  children,
  detail,
}: {
  title: string;
  children: ReactNode;
  detail?: string;
}) {
  return (
    <section className="panel">
      <div className="panel-heading">
        <div>
          <h2>{title}</h2>
          {detail && <p className="muted">{detail}</p>}
        </div>
      </div>
      {children}
    </section>
  );
}
export function EmptyState({
  title,
  children,
}: {
  title: string;
  children?: ReactNode;
}) {
  return (
    <section className="panel empty-state">
      <h2>{title}</h2>
      <p className="muted">{children}</p>
    </section>
  );
}
export function PageTitle({
  title,
  description,
  children,
}: {
  title: string;
  description: string;
  children?: ReactNode;
}) {
  return (
    <div className="section-title">
      <div>
        <p className="eyebrow">PALOMAR WORKSPACE</p>
        <h1>{title}</h1>
        <p className="subtitle">{description}</p>
      </div>
      {children}
    </div>
  );
}

export function Dialog({
  title,
  close,
  children,
}: {
  title: string;
  close: () => void;
  children: ReactNode;
}) {
  const ref = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const dialog = ref.current;
    dialog?.showModal();
    return () => dialog?.close();
  }, []);
  return (
    <dialog
      className="workspace-dialog"
      ref={ref}
      aria-label={title}
      onCancel={(event) => {
        event.preventDefault();
        close();
      }}
    >
      <h2>{title}</h2>
      {children}
    </dialog>
  );
}

export function Button({
  variant = "secondary",
  className = "",
  ...props
}: ComponentProps<"button"> & {
  variant?: "primary" | "secondary" | "danger";
}) {
  return (
    <button
      {...props}
      className={`ui-button ui-button--${variant} ${className}`}
    />
  );
}

/** Long lists render this many rows at a time; a filter narrows them first. */
export const PAGE_SIZE = 50;

/** Reveals the next page of a long list and says how much is still hidden. */
export function ShowMore({
  shown,
  total,
  noun,
  onMore,
}: {
  shown: number;
  total: number;
  noun: string;
  onMore: () => void;
}) {
  if (shown >= total) return null;
  return (
    <div className="show-more">
      <span className="muted">
        Showing {shown} of {total} {noun}
      </span>
      <Button type="button" onClick={onMore}>
        Show {Math.min(PAGE_SIZE, total - shown)} more
      </Button>
    </div>
  );
}

export function CopyButton({
  value,
  label = "Copy",
  className = "",
  "aria-label": ariaLabel,
}: {
  value: string;
  label?: string;
  className?: string;
  "aria-label"?: string;
}) {
  // The outcome belongs to the value it copied, so a reused button resets when the value changes.
  const [outcome, setOutcome] = useState<{
    value: string;
    copied: boolean;
  } | null>(null);
  const fallback = useRef<HTMLTextAreaElement>(null);
  const result = outcome?.value === value ? outcome.copied : null;
  useEffect(() => {
    if (result === false) fallback.current?.select();
    if (result !== true) return;
    const timer = setTimeout(() => setOutcome(null), COPIED_FOR);
    return () => clearTimeout(timer);
  }, [result]);
  function copy() {
    // Plain-http origins have no clipboard API; show the value to select instead.
    if (!navigator.clipboard) return setOutcome({ value, copied: false });
    void navigator.clipboard
      .writeText(value)
      .then(() => setOutcome({ value, copied: true }))
      .catch(() => setOutcome({ value, copied: false }));
  }
  return (
    <>
      <Button
        type="button"
        className={className}
        aria-label={result ? undefined : ariaLabel}
        onClick={copy}
      >
        {result ? "Copied" : label}
      </Button>
      <span className="sr-only" role="status">
        {result ? "Copied to clipboard." : ""}
      </span>
      {result === false && (
        <textarea
          ref={fallback}
          className="copy-fallback"
          readOnly
          aria-label={`${label}: select the text and copy it`}
          value={value}
          rows={Math.min(value.split("\n").length, 6)}
        />
      )}
    </>
  );
}
const COPIED_FOR = 2000;

/** A success notice that shows the ID the API returned, ready to copy into code. */
export function ResultNotice({
  text,
  id,
  className = "notice success",
}: {
  text: string;
  id?: string;
  className?: string;
}) {
  return (
    <p className={className} role="status">
      {text}
      {id && (
        <span className="result-id">
          <code>{id}</code>
          <CopyButton value={id} label="Copy ID" />
        </span>
      )}
    </p>
  );
}

export function DeleteButton({
  name,
  disabled,
  description,
  remove,
}: {
  name: string;
  disabled: boolean;
  description: string;
  remove: () => Promise<unknown>;
}) {
  const [confirm, setConfirm] = useState(false);
  return (
    <>
      <Button
        variant="danger"
        disabled={disabled}
        onClick={() => setConfirm(true)}
      >
        Delete empty {name}
      </Button>
      {confirm && (
        <Dialog title={`Delete ${name}?`} close={() => setConfirm(false)}>
          <p>{description}</p>
          <div className="inline-form">
            <Button
              autoFocus
              disabled={disabled}
              onClick={() => setConfirm(false)}
            >
              Keep {name}
            </Button>
            <Button
              variant="danger"
              disabled={disabled}
              onClick={() => {
                void remove().then(() => setConfirm(false));
              }}
            >
              Confirm deletion
            </Button>
          </div>
        </Dialog>
      )}
    </>
  );
}

/**
 * A destructive control that asks first. The dialog closes before the action
 * runs, so the caller's panel-level error or notice is visible rather than
 * hidden behind the modal.
 */
export function ConfirmButton({
  children,
  title,
  description,
  confirmLabel,
  cancelLabel = "Cancel",
  disabled,
  onConfirm,
  variant = "danger",
  "aria-label": ariaLabel,
}: {
  children: ReactNode;
  title: string;
  description: ReactNode;
  confirmLabel: string;
  cancelLabel?: string;
  disabled?: boolean;
  onConfirm: () => unknown;
  variant?: "secondary" | "danger";
  "aria-label"?: string;
}) {
  const [open, setOpen] = useState(false);
  const opener = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    if (!open) return;
    const button = opener.current;
    // Restore focus after React removes the modal and the opener is no longer inert.
    return () => button?.focus();
  }, [open]);
  const dismiss = () => setOpen(false);
  return (
    <>
      <Button
        ref={opener}
        type="button"
        variant={variant}
        disabled={disabled}
        aria-label={ariaLabel}
        aria-haspopup="dialog"
        onClick={() => setOpen(true)}
      >
        {children}
      </Button>
      {open && (
        <Dialog title={title} close={dismiss}>
          <p>{description}</p>
          <div className="dialog-actions">
            <Button type="button" autoFocus onClick={dismiss}>
              {cancelLabel}
            </Button>
            <Button
              type="button"
              variant="danger"
              disabled={disabled}
              onClick={() => {
                dismiss();
                void onConfirm();
              }}
            >
              {confirmLabel}
            </Button>
          </div>
        </Dialog>
      )}
    </>
  );
}

// Wrapping labels keep existing accessible names; the hint stays outside the label text.
export function Field({
  label,
  hint,
  className = "",
  children,
}: {
  label: string;
  hint?: ReactNode;
  className?: string;
  children: ReactNode;
}) {
  return (
    <div className={`field ${className}`}>
      <label>
        <span className="field-label">{label}</span>
        {children}
      </label>
      {hint && <small className="field-hint">{hint}</small>}
    </div>
  );
}

export function FormGrid({ children }: { children: ReactNode }) {
  return <div className="form-grid">{children}</div>;
}

export function FormActions({ children }: { children: ReactNode }) {
  return <div className="form-actions">{children}</div>;
}

export function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  const units = ["KB", "MB", "GB"];
  let value = bytes / 1024;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit += 1;
  }
  return `${value.toFixed(value < 10 ? 1 : 0)} ${units[unit]}`;
}

export function singleFile(
  files: ArrayLike<File> | null,
): { file: File } | { error: string } | null {
  if (!files || files.length === 0) return null;
  if (files.length > 1) return { error: "Drop one file at a time." };
  return { file: files[0]! };
}

function carriesFiles(event: globalThis.DragEvent) {
  return event.dataTransfer?.types.includes("Files") ?? false;
}

// The native input stays in the label so click, keyboard, and automation still open it.
export function FileDropzone({
  label,
  file,
  disabled,
  hint,
  onFile,
}: {
  label: string;
  file: File | null;
  disabled: boolean;
  hint?: string;
  onFile: (file: File | null) => void;
}) {
  const [over, setOver] = useState(false);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    // A drop that misses the zone must not navigate away from the portal.
    const block = (event: globalThis.DragEvent) => {
      if (carriesFiles(event)) event.preventDefault();
    };
    window.addEventListener("dragover", block);
    window.addEventListener("drop", block);
    return () => {
      window.removeEventListener("dragover", block);
      window.removeEventListener("drop", block);
    };
  }, []);
  function choose(files: ArrayLike<File> | null) {
    const result = singleFile(files);
    if (!result) return;
    if ("error" in result) {
      setError(result.error);
      return;
    }
    setError(null);
    onFile(result.file);
  }
  function hover(event: DragEvent<HTMLDivElement>) {
    if (!carriesFiles(event.nativeEvent)) return;
    event.preventDefault();
    event.dataTransfer.dropEffect = disabled ? "none" : "copy";
    if (!disabled) setOver(true);
  }
  const state = [
    "dropzone",
    over && "is-over",
    file && "has-file",
    disabled && "is-disabled",
  ]
    .filter(Boolean)
    .join(" ");
  return (
    <div className="field dropzone-field">
      <span className="field-label" aria-hidden="true">
        {label}
      </span>
      <div
        className={state}
        onDragEnter={hover}
        onDragOver={hover}
        onDragLeave={(event) => {
          if (!event.currentTarget.contains(event.relatedTarget as Node | null))
            setOver(false);
        }}
        onDrop={(event) => {
          event.preventDefault();
          setOver(false);
          if (!disabled) choose(event.dataTransfer.files);
        }}
      >
        <label className="dropzone-target">
          <input
            type="file"
            className="sr-only"
            aria-label={label}
            disabled={disabled}
            onChange={(event) => {
              choose(event.target.files);
              // Clearing lets the same file be chosen again after removal.
              event.target.value = "";
            }}
          />
          {file ? (
            <span className="dropzone-file">
              <strong>{file.name}</strong>
              <small>
                {formatBytes(file.size)} · {file.type || "unknown type"} ·
                choose another file or drop to replace
              </small>
            </span>
          ) : (
            <span className="dropzone-empty">
              <strong>
                {over ? "Release to add the file" : "Drop a file here"}
              </strong>
              <small>
                or <span className="dropzone-browse">browse your files</span>
              </small>
            </span>
          )}
        </label>
        {file && (
          <Button
            type="button"
            disabled={disabled}
            aria-label={`Remove ${file.name}`}
            onClick={() => {
              setError(null);
              onFile(null);
            }}
          >
            Remove
          </Button>
        )}
      </div>
      {error ? (
        <small className="field-error" role="alert">
          {error}
        </small>
      ) : (
        hint && <small className="field-hint">{hint}</small>
      )}
    </div>
  );
}

export interface Choice {
  value: string;
  title: ReactNode;
  detail?: ReactNode;
  meta?: ReactNode;
}

// Radio choices show what each option is; native selects only show one line of text.
export function Choices({
  label,
  choices,
  value,
  onChange,
  disabled = false,
  layout = "rows",
  empty,
  missing,
}: {
  label: string;
  choices: Choice[];
  value: string;
  onChange: (value: string) => void;
  disabled?: boolean;
  layout?: "rows" | "cards";
  empty?: ReactNode;
  missing?: string;
}) {
  const name = useId();
  if (!choices.length)
    return (
      <div className="field">
        <span className="field-label">{label}</span>
        <p className="choice-empty">{empty}</p>
      </div>
    );
  return (
    <fieldset
      className={`field choices choices--${layout}`}
      disabled={disabled}
    >
      <legend className="field-label">{label}</legend>
      {value &&
        missing &&
        !choices.some((choice) => choice.value === value) && (
          <small className="field-error" role="alert">
            {missing}
          </small>
        )}
      <div className="choice-options">
        {choices.map((choice) => (
          <label className="choice" key={choice.value}>
            <input
              type="radio"
              name={name}
              value={choice.value}
              checked={choice.value === value}
              onChange={() => onChange(choice.value)}
            />
            <span className="choice-body">
              <span className="choice-title">{choice.title}</span>
              {choice.detail && (
                <small className="choice-detail">{choice.detail}</small>
              )}
            </span>
            {choice.meta && (
              <small className="choice-meta">{choice.meta}</small>
            )}
          </label>
        ))}
      </div>
    </fieldset>
  );
}

// A single possible value is shown as text instead of a control with nothing to choose.
export function StaticChoice({
  label,
  title,
  detail,
}: {
  label: string;
  title: ReactNode;
  detail?: ReactNode;
}) {
  return (
    <div className="field" role="group" aria-label={label}>
      <span className="field-label">{label}</span>
      <p className="static-choice">
        <strong>{title}</strong>
        {detail && <span>{detail}</span>}
      </p>
    </div>
  );
}
