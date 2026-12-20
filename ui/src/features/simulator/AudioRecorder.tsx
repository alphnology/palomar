import { useEffect, useRef, useState } from "react";
import { Button } from "../../components/ui/Primitives";
import {
  AudioCapture,
  MAX_RECORDING_SECONDS,
  recordingMime,
  type CaptureState,
} from "./audioCapture";

export function AudioRecorder({
  disabled,
  send,
}: {
  disabled: boolean;
  send: (file: File, voice: boolean, signal: AbortSignal) => Promise<boolean>;
}) {
  const [state, setState] = useState<CaptureState>({ kind: "idle" });
  const [preview, setPreview] = useState<string | null>(null);
  const [sending, setSending] = useState(false);
  const [sendError, setSendError] = useState<string | null>(null);
  const capture = useRef<AudioCapture | null>(null);
  if (!capture.current) capture.current = new AudioCapture(setState);
  const pending = useRef<AbortController | null>(null);
  const alive = useRef(true);
  useEffect(() => {
    alive.current = true;
    return () => {
      alive.current = false;
      capture.current?.dispose();
      pending.current?.abort();
    };
  }, []);
  const file = state.kind === "ready" ? state.file : null;
  useEffect(() => {
    if (!file) {
      setPreview(null);
      return;
    }
    const url = URL.createObjectURL(file);
    setPreview(url);
    return () => URL.revokeObjectURL(url);
  }, [file]);
  const supported =
    typeof navigator !== "undefined" &&
    !!navigator.mediaDevices?.getUserMedia &&
    recordingMime() !== null;
  function cancel() {
    setSendError(null);
    pending.current?.abort();
    capture.current?.cancel();
  }
  async function submit() {
    if (state.kind !== "ready" || disabled || sending) return;
    const controller = new AbortController();
    pending.current = controller;
    setSending(true);
    setSendError(null);
    try {
      const sent = await send(state.file, state.voice, controller.signal);
      if (alive.current && !controller.signal.aborted) {
        if (sent) capture.current?.cancel();
        else
          setSendError(
            "The recording was not sent. You can retry or discard it.",
          );
      }
    } catch {
      if (alive.current && !controller.signal.aborted)
        setSendError(
          "The recording was not sent. You can retry or discard it.",
        );
    } finally {
      if (pending.current === controller) pending.current = null;
      if (alive.current) setSending(false);
    }
  }
  return (
    <details
      className="quick-send audio-recorder"
      onToggle={(event) => {
        if (!event.currentTarget.open) cancel();
      }}
    >
      <summary>Record audio</summary>
      <p className="muted">
        Record up to {MAX_RECORDING_SECONDS} seconds or 5 MiB. Your microphone
        opens only when you start. MP4 recordings send as basic audio; Ogg/Opus
        recordings send as voice notes.
      </p>
      {!supported && (
        <p role="status">
          Recording needs a secure browser context and a supported Ogg/Opus or
          MP4 encoder. You can upload an audio file instead.
        </p>
      )}
      {sendError && <p role="alert">{sendError}</p>}
      {state.kind === "error" && <p role="alert">{state.message}</p>}
      {state.kind === "requesting" && (
        <p role="status">Waiting for microphone permission…</p>
      )}
      {state.kind === "recording" && <p role="status">Recording…</p>}
      {state.kind === "ready" && preview && (
        <>
          <audio controls src={preview} aria-label="Recorded audio preview" />
          <p>{state.voice ? "Voice note" : "Audio recording"}</p>
        </>
      )}
      {(state.kind === "idle" || state.kind === "error") && (
        <Button
          disabled={disabled || !supported}
          onClick={() => void capture.current?.start()}
        >
          Start recording
        </Button>
      )}
      {state.kind === "recording" && (
        <Button onClick={() => capture.current?.stop()}>Stop recording</Button>
      )}
      {state.kind !== "idle" && (
        <Button onClick={cancel}>Discard recording</Button>
      )}
      {state.kind === "ready" && (
        <Button disabled={disabled || sending} onClick={() => void submit()}>
          {sending ? "Sending recording…" : "Send recording"}
        </Button>
      )}
    </details>
  );
}
