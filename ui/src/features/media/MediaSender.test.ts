import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, expect, it, vi } from "vitest";
import { mediaKind, mediaSendPayload, MediaSender } from "./MediaSender";
import { MediaAttachment } from "../messaging/MediaAttachment";
import { fetchMediaBlob } from "../../lib/api/media";
import { snapshot } from "../../test/fixtures";
import { applyEvent, initialModel, parseEvent } from "../../protocol";
import { Simulator } from "../../app";
import type { Message } from "../../protocol";

const sent = {
  id: "media.palomar.1",
  kind: "document" as const,
  filename: "<sample>.pdf",
  mime_type: "application/pdf",
  file_size: 12,
  sha256: "a".repeat(64),
};
const message: Message = {
  id: "wamid.media.1",
  phone_number_id: "1000000000000201",
  wa_id: "15551230001",
  direction: "outbound",
  body: "<caption>",
  media: sent,
  status: "delivered",
  timestamp: "1700000000",
  error: null,
  callback_data: null,
  reply_to: null,
};
afterEach(() => vi.unstubAllGlobals());

it("builds media-ID requests and limits optional fields to supported kinds", () => {
  expect(
    mediaSendPayload(
      "document",
      sent.id,
      "15551230001",
      "caption",
      "invoice.pdf",
    ),
  ).toEqual({
    messaging_product: "whatsapp",
    recipient_type: "individual",
    to: "15551230001",
    type: "document",
    document: { id: sent.id, caption: "caption", filename: "invoice.pdf" },
  });
  expect(
    mediaSendPayload("audio", sent.id, "15551230001", "unused", "unused"),
  ).toHaveProperty("audio", { id: sent.id });
  for (const [mime, kind] of [
    ["image/png", "image"],
    ["image/webp", "sticker"],
    ["audio/ogg; codecs=opus", "audio"],
    ["video/mp4", "video"],
    ["text/plain", "document"],
    ["application/pdf", "document"],
  ])
    expect(mediaKind(mime!)).toBe(kind);
  expect(mediaKind("unknown/type")).toBe(null);
});

it("renders an explicit file choice and keeps send unavailable until selected", () => {
  const media = {
    ...sent,
    phone_number_id: message.phone_number_id,
    created_at: "1700000000",
  };
  const state = {
    ...snapshot,
    data: { ...snapshot.data, media: { [sent.id]: media } },
  };
  const html = renderToStaticMarkup(
    createElement(MediaSender, {
      state,
      disabled: false,
      send: async () => {},
    }),
  );
  expect(html).toContain("Choose an uploaded file");
  expect(html).toContain("&lt;sample&gt;.pdf");
  expect(html).toContain("Send media message");
  expect(html).toContain("disabled");
});

it("validates media message metadata and retains it through status updates", () => {
  let model = applyEvent(initialModel, {
    id: 1,
    type: "snapshot",
    data: { state: snapshot, missed_events: 0 },
  });
  model = applyEvent(
    model,
    parseEvent(
      JSON.stringify({ id: 2, type: "message_changed", data: message }),
    ),
  );
  model = applyEvent(
    model,
    parseEvent(
      JSON.stringify({
        id: 3,
        type: "message_changed",
        data: { ...message, status: "read" },
      }),
    ),
  );
  expect(model.snapshot?.data.messages).toHaveLength(1);
  expect(model.snapshot?.data.messages[0]?.media).toEqual(sent);
  for (const bad of [{ kind: "unknown" }, { sha256: "bad" }, { file_size: -1 }])
    expect(() =>
      parseEvent(
        JSON.stringify({
          id: 4,
          type: "message_changed",
          data: { ...message, media: { ...sent, ...bad } },
        }),
      ),
    ).toThrow();
});

it("renders escaped attachment metadata and handles deleted files without fetching", () => {
  const fetch = vi.fn();
  vi.stubGlobal("fetch", fetch);
  const state = {
    ...snapshot,
    data: { ...snapshot.data, messages: [message] },
  };
  const html = renderToStaticMarkup(
    createElement(Simulator, {
      model: { ...initialModel, snapshot: state },
      connected: true,
    }),
  );
  expect(html).toContain("&lt;sample&gt;.pdf");
  expect(html).toContain("&lt;caption&gt;");
  expect(html).toContain("Attachment unavailable");
  expect(html).toContain("Attachment access token");
  expect(fetch).not.toHaveBeenCalled();
  const available = renderToStaticMarkup(
    createElement(MediaAttachment, {
      media: sent,
      token: "not-in-html",
      available: true,
      active: false,
      disabled: false,
      activate: () => {},
    }),
  );
  expect(available).toContain("Load document download");
  expect(available).not.toContain("Close preview");
  expect(available).not.toContain("not-in-html");
  expect(available).not.toContain("blob:");
  // An open preview carries its own close control.
  const open = renderToStaticMarkup(
    createElement(MediaAttachment, {
      media: sent,
      token: "not-in-html",
      available: true,
      active: true,
      disabled: false,
      activate: () => {},
      deactivate: () => {},
    }),
  );
  expect(open).toContain(
    `aria-label="Close preview of ${"&lt;sample&gt;.pdf"}"`,
  );
  expect(open).not.toContain("Load document download");
  expect(fetch).not.toHaveBeenCalled();
});

it("fetches metadata and bytes only from local routes with authorization headers", async () => {
  const fetch = vi
    .fn()
    .mockResolvedValueOnce(
      new Response(
        JSON.stringify({
          url: `https://configured.example/_media/${sent.id}?expires=123&signature=abc`,
        }),
        { status: 200 },
      ),
    )
    .mockResolvedValueOnce(
      new Response("file bytes", {
        status: 200,
        headers: { "content-type": sent.mime_type },
      }),
    );
  vi.stubGlobal("fetch", fetch);
  const controller = new AbortController();
  const blob = await fetchMediaBlob(
    sent.id,
    "private-token",
    controller.signal,
  );
  expect(await blob.text()).toBe("file bytes");
  expect(fetch.mock.calls.map((call) => call[0])).toEqual([
    `/v26.0/${sent.id}`,
    `/_media/${sent.id}?expires=123&signature=abc`,
  ]);
  for (const [, init] of fetch.mock.calls) {
    expect(init.headers.Authorization).toBe("Bearer private-token");
    expect(init.signal).toBeInstanceOf(AbortSignal);
  }
});

it("does not follow unexpected metadata paths or continue after auth failures", async () => {
  const fetch = vi.fn().mockResolvedValue(
    new Response(JSON.stringify({ url: "https://external.example/steal" }), {
      status: 200,
    }),
  );
  vi.stubGlobal("fetch", fetch);
  await expect(fetchMediaBlob(sent.id, "private-token")).rejects.toThrow(
    "invalid download URL",
  );
  expect(fetch).toHaveBeenCalledTimes(1);
  fetch
    .mockReset()
    .mockResolvedValue(
      new Response(
        JSON.stringify({ error: { error_data: { details: "Invalid token" } } }),
        { status: 401 },
      ),
    );
  await expect(fetchMediaBlob(sent.id, "private-token")).rejects.toThrow(
    "Invalid token",
  );
  expect(fetch).toHaveBeenCalledTimes(1);
});

it("cancels the active attachment fetch when its caller closes the preview", async () => {
  let started = () => {};
  const ready = new Promise<void>((resolve) => {
    started = resolve;
  });
  const fetch = vi
    .fn()
    .mockResolvedValueOnce(
      new Response(
        JSON.stringify({
          url: `http://localhost/_media/${sent.id}?expires=1&signature=abc`,
        }),
        { status: 200 },
      ),
    )
    .mockImplementationOnce(
      (_path, init) =>
        new Promise((_resolve, reject) => {
          init.signal.addEventListener("abort", () =>
            reject(new DOMException("Preview closed", "AbortError")),
          );
          started();
        }),
    );
  vi.stubGlobal("fetch", fetch);
  const controller = new AbortController();
  const result = fetchMediaBlob(sent.id, "token", controller.signal);
  const rejected = expect(result).rejects.toThrow("Preview closed");
  await ready;
  expect(fetch).toHaveBeenCalledTimes(2);
  controller.abort();
  await rejected;
});
