import { afterEach, expect, it, vi } from "vitest";
import {
  AudioCapture,
  MAX_RECORDING_BYTES,
  type CaptureEnvironment,
  type CaptureState,
} from "./audioCapture";

class Recorder {
  state: RecordingState = "inactive";
  ondataavailable: ((event: BlobEvent) => void) | null = null;
  onstop: (() => void) | null = null;
  onerror: (() => void) | null = null;
  payload: Blob;
  mimeType: string;
  constructor(mimeType: string) {
    this.mimeType = mimeType;
    this.payload = new Blob(["recorded audio"], { type: mimeType });
  }
  start() {
    this.state = "recording";
  }
  data(blob: Blob) {
    this.ondataavailable?.({ data: blob } as BlobEvent);
  }
  stop() {
    this.state = "inactive";
    this.data(this.payload);
    this.onstop?.();
  }
}
function setup(actual?: string, supports = (_mime: string) => true) {
  const states: CaptureState[] = [];
  const track = { stop: vi.fn(), onended: null as (() => void) | null };
  const stream = { getTracks: () => [track] } as unknown as MediaStream;
  let recorder: Recorder;
  const environment: CaptureEnvironment = {
    supports,
    open: vi.fn(async () => stream),
    create: (_stream, mime) => {
      recorder = new Recorder(actual ?? mime);
      return recorder as unknown as MediaRecorder;
    },
  };
  const capture = new AudioCapture((state) => states.push(state), environment);
  return {
    capture,
    states,
    track,
    stream,
    environment,
    recorder: () => recorder!,
  };
}
afterEach(() => vi.useRealTimers());
it("preserves Ogg/Opus recorder output as a voice file and closes the microphone", async () => {
  const t = setup();
  await t.capture.start();
  t.capture.stop();
  const result = t.states.at(-1);
  expect(result?.kind).toBe("ready");
  if (result?.kind !== "ready") throw new Error("Missing recording");
  expect(result.voice).toBe(true);
  expect(result.file.type).toBe("audio/ogg;codecs=opus");
  expect(result.file.name).toBe("recording.ogg");
  expect(await result.file.text()).toBe("recorded audio");
  expect(t.track.stop).toHaveBeenCalledTimes(1);
});
it("sends MP4 as basic audio without assigning a voice or Ogg label", async () => {
  const t = setup(undefined, (mime) => mime.startsWith("audio/mp4"));
  await t.capture.start();
  t.capture.stop();
  const result = t.states.at(-1);
  expect(result?.kind).toBe("ready");
  if (result?.kind !== "ready") throw new Error("Missing recording");
  expect(result.voice).toBe(false);
  expect(result.file.name).toBe("recording.m4a");
  expect(result.file.type).toContain("audio/mp4");
});
it("does not request a microphone when every supported native encoding is unavailable", async () => {
  const t = setup(undefined, () => false);
  await t.capture.start();
  expect(t.environment.open).not.toHaveBeenCalled();
  expect(t.states.at(-1)?.kind).toBe("error");
});
it("cancels a permission request and closes a stream that arrives after disposal", async () => {
  const t = setup();
  let resolve!: (stream: MediaStream) => void;
  t.environment.open = () =>
    new Promise((done) => {
      resolve = done;
    });
  const start = t.capture.start();
  t.capture.cancel();
  resolve(t.stream);
  await start;
  expect(t.track.stop).toHaveBeenCalledTimes(1);
  expect(t.states.at(-1)).toEqual({ kind: "idle" });
});
it.each(["NotAllowedError", "NotFoundError", "NotReadableError"])(
  "handles %s without producing a file",
  async (name) => {
    const t = setup();
    t.environment.open = async () => {
      throw new DOMException("private device name", name);
    };
    await t.capture.start();
    expect(t.states.at(-1)?.kind).toBe("error");
    expect(JSON.stringify(t.states)).not.toContain("private device");
  },
);
it.each(["audio/webm;codecs=opus", "audio/ogg;codecs=opus-invalid"])(
  "refuses incompatible recorder output %s rather than relabeling it",
  async (mime) => {
    const t = setup(mime);
    await t.capture.start();
    t.capture.stop();
    expect(t.states.at(-1)?.kind).toBe("error");
    expect(t.track.stop).toHaveBeenCalledTimes(1);
  },
);
it("bounds bytes and closes all resources on recorder errors or disconnection", async () => {
  const t = setup();
  await t.capture.start();
  t.recorder().data(new Blob([new Uint8Array(MAX_RECORDING_BYTES + 1)]));
  expect(t.states.at(-1)?.kind).toBe("error");
  expect(t.track.stop).toHaveBeenCalledTimes(1);
  await t.capture.start();
  t.recorder().onerror?.();
  expect(t.states.at(-1)?.kind).toBe("error");
  await t.capture.start();
  t.track.onended?.();
  expect(t.states.at(-1)?.kind).toBe("error");
  expect(t.track.stop).toHaveBeenCalledTimes(3);
});
it("stops at sixty seconds and releases resources even after a later cancel", async () => {
  vi.useFakeTimers();
  const t = setup();
  await t.capture.start();
  vi.advanceTimersByTime(60_000);
  expect(t.states.at(-1)?.kind).toBe("ready");
  expect(t.track.stop).toHaveBeenCalledTimes(1);
  t.capture.cancel();
  vi.runAllTimers();
  expect(t.states.at(-1)).toEqual({ kind: "idle" });
});
it("rejects empty output and mismatched chunk types", async () => {
  for (const payload of [
    new Blob([]),
    new Blob(["bad"], { type: "audio/webm" }),
  ]) {
    const t = setup();
    await t.capture.start();
    t.recorder().payload = payload;
    t.capture.stop();
    expect(t.states.at(-1)?.kind).toBe("error");
  }
});
