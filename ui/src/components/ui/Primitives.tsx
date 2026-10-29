import { useEffect, useRef, useState } from "react";
import type { ButtonHTMLAttributes, ReactNode } from "react";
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
}: ButtonHTMLAttributes<HTMLButtonElement> & {
  variant?: "primary" | "secondary" | "danger";
}) {
  return (
    <button
      {...props}
      className={`ui-button ui-button--${variant} ${className}`}
    />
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
