/** Browser-native recording with explicit encoding, bounded retention and cancellable permission. */
export const MAX_RECORDING_BYTES = 5 * 1024 * 1024;
export const MAX_RECORDING_SECONDS = 60;
const CODECS = [
  "audio/ogg;codecs=opus",
  "audio/mp4;codecs=mp4a.40.2",
  "audio/mp4",
];
export type CaptureState =
  | { kind: "idle" | "requesting" | "recording" }
  | { kind: "ready"; file: File; voice: boolean }
  | { kind: "error"; message: string };
export interface CaptureEnvironment {
  supports: (mime: string) => boolean;
  open: () => Promise<MediaStream>;
  create: (stream: MediaStream, mime: string) => MediaRecorder;
}
const browser: CaptureEnvironment = {
  supports: (mime) =>
    typeof MediaRecorder !== "undefined" && MediaRecorder.isTypeSupported(mime),
  open: () =>
    navigator.mediaDevices.getUserMedia({
      audio: { channelCount: { exact: 1 } },
    }),
  create: (stream, mimeType) => new MediaRecorder(stream, { mimeType }),
};
export function recordingMime(environment = browser): string | null {
  return CODECS.find(environment.supports) ?? null;
}
function encoding(mime: string) {
  const essence = mime.split(";")[0]?.trim().toLowerCase();
  if (essence === "audio/mp4") return { extension: "m4a", voice: false };
  if (
    essence === "audio/ogg" &&
    /(?:^|;)\s*codecs\s*=\s*(?:"opus"|opus)\s*(?:;|$)/i.test(mime)
  )
    return { extension: "ogg", voice: true };
  return null;
}
export class AudioCapture {
  private generation = 0;
  private stream: MediaStream | null = null;
  private recorder: MediaRecorder | null = null;
  private chunks: Blob[] = [];
  private bytes = 0;
  private timer: ReturnType<typeof setTimeout> | undefined;
  private readonly changed: (state: CaptureState) => void;
  private readonly environment: CaptureEnvironment;
  constructor(changed: (state: CaptureState) => void, environment = browser) {
    this.changed = changed;
    this.environment = environment;
  }
  async start() {
    this.dispose();
    const generation = this.generation;
    const mime = recordingMime(this.environment);
    if (!mime) {
      this.fail(
        "This browser cannot record Ogg/Opus or MP4 audio. You can still upload an audio file.",
      );
      return;
    }
    this.changed({ kind: "requesting" });
    try {
      const stream = await this.environment.open();
      if (generation !== this.generation) {
        stream.getTracks().forEach((track) => track.stop());
        return;
      }
      this.stream = stream;
      for (const track of stream.getTracks())
        track.onended = () =>
          this.fail("The microphone disconnected. Please record again.");
      const recorder = this.environment.create(stream, mime);
      this.recorder = recorder;
      recorder.ondataavailable = (event) => {
        if (generation !== this.generation || !event.data.size) return;
        this.bytes += event.data.size;
        if (this.bytes > MAX_RECORDING_BYTES || this.chunks.length >= 512) {
          this.fail(
            "Recording exceeded the 5 MiB limit. Please record a shorter clip.",
          );
          return;
        }
        this.chunks.push(event.data);
      };
      recorder.onerror = () =>
        this.fail("The browser could not record audio. Please try again.");
      recorder.onstop = () => {
        if (generation !== this.generation) return;
        const actualMime = recorder.mimeType;
        const format = encoding(actualMime);
        if (
          !format ||
          !this.bytes ||
          this.chunks.some(
            (chunk) =>
              chunk.type &&
              chunk.type.split(";")[0]?.trim().toLowerCase() !==
                actualMime.split(";")[0]?.trim().toLowerCase(),
          )
        ) {
          this.fail(
            "The browser produced empty or unsupported audio. No recording was sent.",
          );
          return;
        }
        const file = new File(this.chunks, `recording.${format.extension}`, {
          type: actualMime,
        });
        this.dispose();
        this.changed({ kind: "ready", file, voice: format.voice });
      };
      recorder.start(250);
      this.timer = setTimeout(() => this.stop(), MAX_RECORDING_SECONDS * 1000);
      this.changed({ kind: "recording" });
    } catch (error) {
      if (generation !== this.generation) return;
      const name = error instanceof Error ? error.name : "";
      this.fail(
        name === "NotAllowedError"
          ? "Microphone permission was denied. Allow access in your browser to record."
          : name === "NotFoundError"
            ? "No microphone is available."
            : "The microphone could not be opened. Check the device and browser permissions.",
      );
    }
  }
  stop() {
    clearTimeout(this.timer);
    this.releaseStream();
    try {
      if (this.recorder?.state !== "inactive") this.recorder?.stop();
    } catch {
      this.fail(
        "The browser could not finish this recording. Please try again.",
      );
    }
  }
  cancel() {
    this.dispose();
    this.changed({ kind: "idle" });
  }
  dispose() {
    this.generation += 1;
    clearTimeout(this.timer);
    if (this.recorder) {
      const recorder = this.recorder;
      this.recorder = null;
      recorder.ondataavailable = null;
      recorder.onstop = null;
      recorder.onerror = null;
      if (recorder.state !== "inactive") {
        try {
          recorder.stop();
        } catch {
          /* Already stopped by the browser. */
        }
      }
    }
    this.releaseStream();
    this.chunks = [];
    this.bytes = 0;
  }
  private releaseStream() {
    for (const track of this.stream?.getTracks() ?? []) {
      track.onended = null;
      track.stop();
    }
    this.stream = null;
  }
  private fail(message: string) {
    this.dispose();
    this.changed({ kind: "error", message });
  }
}
