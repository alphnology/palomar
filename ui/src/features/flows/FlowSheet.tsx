import type { ReactNode } from "react";

/**
 * The frame WhatsApp draws around a Flow screen: a header with the screen title,
 * a back arrow from the second screen on, the menu and close buttons, and a thin
 * progress bar under it.
 */
export function FlowSheet({
  title,
  progress,
  busy = false,
  back,
  close,
  children,
}: {
  title?: string;
  /** Share of the Flow behind this screen, from 0 to 1. */
  progress?: number;
  busy?: boolean;
  back?: () => void;
  close?: () => void;
  children?: ReactNode;
}) {
  return (
    <div className="flow-player" aria-busy={busy}>
      <header className="flow-sheet-header">
        {back && (
          <button
            type="button"
            className="flow-icon-button"
            aria-label="Back"
            disabled={busy}
            onClick={back}
          >
            <svg viewBox="0 0 24 24" aria-hidden="true">
              <path d="M20 11H7.8l5.6-5.6L12 4l-8 8 8 8 1.4-1.4L7.8 13H20v-2Z" />
            </svg>
          </button>
        )}
        <h2 className="flow-sheet-title">{title}</h2>
        {busy ? (
          <span
            className="flow-spinner"
            role="status"
            aria-label="Updating Flow"
          />
        ) : (
          <span className="flow-icon-button" aria-hidden="true">
            <svg viewBox="0 0 24 24">
              <path d="M12 8a2 2 0 1 0 0-4 2 2 0 0 0 0 4Zm0 2a2 2 0 1 0 0 4 2 2 0 0 0 0-4Zm0 6a2 2 0 1 0 0 4 2 2 0 0 0 0-4Z" />
            </svg>
          </span>
        )}
        {close && (
          <button
            type="button"
            className="flow-icon-button"
            aria-label="Close Flow"
            onClick={close}
          >
            <svg viewBox="0 0 24 24" aria-hidden="true">
              <path d="M19 6.4 17.6 5 12 10.6 6.4 5 5 6.4 10.6 12 5 17.6 6.4 19l5.6-5.6 5.6 5.6 1.4-1.4-5.6-5.6L19 6.4Z" />
            </svg>
          </button>
        )}
      </header>
      {progress !== undefined && (
        <progress
          className="flow-progress"
          aria-label="Flow progress"
          max={1}
          value={Math.min(1, progress)}
        />
      )}
      {children}
    </div>
  );
}

/** The line under WhatsApp's Flow button: who runs this Flow. */
export function ManagedBy({ business }: { business: string }) {
  return (
    <p className="flow-managed">
      <span className="flow-managed-avatar" aria-hidden="true">
        {business.slice(0, 1).toUpperCase()}
      </span>
      Managed by {business}.{" "}
      <span className="flow-managed-link">Learn more</span>
    </p>
  );
}
