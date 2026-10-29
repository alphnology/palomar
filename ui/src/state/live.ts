import { parseEvent } from "../protocol";
import type { LiveEvent } from "../protocol";

export type ConnectionStatus =
  "connecting" | "syncing" | "live" | "reconnecting" | "incompatible";
export interface EventSourceLike {
  readonly readyState: number;
  onopen: ((event: Event) => void) | null;
  onerror: ((event: Event) => void) | null;
  onmessage: ((event: MessageEvent<string>) => void) | null;
  close(): void;
}

export function connectLive(
  onEvent: (event: LiveEvent) => void,
  onStatus: (status: ConnectionStatus) => void,
  onIssue: (issue: string | null) => void,
  createSource: () => EventSourceLike = () =>
    new EventSource("/_emulator/events"),
): () => void {
  let disposed = false;
  let failures = 0;
  let failedHandshakes = 0;
  let source: EventSourceLike | undefined;
  let timer: ReturnType<typeof setTimeout> | undefined;
  const close = (current: EventSourceLike | undefined) => {
    if (!current) return;
    current.onopen = null;
    current.onerror = null;
    current.onmessage = null;
    current.close();
  };
  const recover = (current: EventSourceLike) => {
    close(current);
    onStatus("reconnecting");
    clearTimeout(timer);
    timer = setTimeout(
      () => {
        if (!disposed) open();
      },
      Math.min(
        1500 * 2 ** Math.min(Math.max(failures, failedHandshakes - 1), 5),
        30000,
      ),
    );
  };
  const open = () => {
    const current = createSource();
    source = current;
    current.onopen = () => {
      if (!disposed && source === current) onStatus("syncing");
    };
    // Native EventSource reconnects using the server's retry interval.
    current.onerror = () => {
      if (disposed || source !== current) return;
      onStatus("reconnecting");
      // Fatal handshake errors (e.g. HTTP 503) stop native retries entirely.
      if (current.readyState === 2) {
        failedHandshakes += 1;
        recover(current);
      }
    };
    current.onmessage = (message) => {
      if (disposed || source !== current) return;
      try {
        const event = parseEvent(message.data);
        onEvent(event);
        if (event.type === "snapshot") {
          failures = 0;
          failedHandshakes = 0;
          onStatus("live");
          onIssue(null);
        }
      } catch (error) {
        onIssue(
          error instanceof Error
            ? error.message
            : "The live stream could not be read.",
        );
        failures += 1;
        if (failures >= 3) {
          close(current);
          clearTimeout(timer);
          onStatus("incompatible");
          onIssue(
            "This server sends an incompatible live protocol. Update the client/server or retry after fixing the connection.",
          );
        } else recover(current);
      }
    };
  };
  onStatus("connecting");
  open();
  return () => {
    disposed = true;
    clearTimeout(timer);
    close(source);
  };
}
