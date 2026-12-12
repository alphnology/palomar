import { expect, it } from "vitest";
import { canReportPlayback } from "./useVoicePlayback";
import type { Message } from "../../protocol";

const voice: Message = {
  id: "voice",
  phone_number_id: "phone",
  wa_id: "user",
  direction: "outbound",
  body: "",
  status: "delivered",
  timestamp: "1700000000",
  error: null,
  reply_to: null,
  callback_data: null,
  media: {
    id: "file",
    kind: "audio",
    voice: true,
    filename: "voice.ogg",
    mime_type: "audio/ogg",
    sha256: "a".repeat(64),
    file_size: 500,
  },
};

it("reports only delivered/read outbound audio voice messages", () => {
  expect(canReportPlayback(voice)).toBe(true);
  expect(canReportPlayback({ ...voice, status: "read" })).toBe(true);
  for (const status of ["accepted", "sent", "played", "failed"] as const)
    expect(canReportPlayback({ ...voice, status })).toBe(false);
  expect(canReportPlayback({ ...voice, direction: "inbound" })).toBe(false);
  expect(
    canReportPlayback({ ...voice, media: { ...voice.media!, voice: false } }),
  ).toBe(false);
  expect(
    canReportPlayback({
      ...voice,
      media: { ...voice.media!, voice: undefined },
    }),
  ).toBe(false);
  expect(
    canReportPlayback({ ...voice, media: { ...voice.media!, kind: "video" } }),
  ).toBe(false);
});
