import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { expect, it } from "vitest";
import { MediaPanel, mediaDownloadPath } from "./MediaPanel";
import { snapshot } from "../../test/fixtures";
import { applyEvent, initialModel, parseEvent } from "../../protocol";

const media = {
  id: "media.palomar.1",
  phone_number_id: "1000000000000201",
  filename: "<sample>.txt",
  mime_type: "text/plain",
  file_size: 12,
  sha256: "a".repeat(64),
  created_at: "1700000000",
};

it("updates metadata from live upload/delete events and reset", () => {
  let model = applyEvent(initialModel, {
    id: 1,
    type: "snapshot",
    data: { state: snapshot, missed_events: 0 },
  });
  const stored = parseEvent(
    JSON.stringify({ id: 2, type: "media_stored", data: media }),
  );
  model = applyEvent(model, stored);
  expect(model.snapshot?.data.media[media.id]).toEqual(media);
  model = applyEvent(model, { ...stored, id: 3 });
  expect(Object.keys(model.snapshot!.data.media)).toHaveLength(1);
  model = applyEvent(
    model,
    parseEvent(
      JSON.stringify({ id: 4, type: "media_deleted", data: media.id }),
    ),
  );
  expect(model.snapshot?.data.media).toEqual({});
  model = applyEvent(model, { ...stored, id: 5 });
  model = applyEvent(model, { id: 6, type: "state_reset", data: snapshot });
  expect(model.snapshot?.data.media).toEqual({});
  expect(() =>
    parseEvent(
      JSON.stringify({
        id: 7,
        type: "media_stored",
        data: { ...media, file_size: -1 },
      }),
    ),
  ).toThrow();
});

it("renders escaped filenames and disables media actions while disconnected", () => {
  const state = {
    ...snapshot,
    data: { ...snapshot.data, media: { [media.id]: media } },
  };
  const html = renderToStaticMarkup(
    createElement(MediaPanel, { state, connected: false }),
  );
  expect(html).toContain("Media library");
  expect(html).toContain("&lt;sample&gt;.txt");
  expect(html).toContain("Download");
  expect(html).toContain("Delete");
  expect(html).toContain("disabled");
  // The shared token is named, not re-entered, on every form.
  expect(html).toContain("Using your default access token.");
  expect(html).not.toContain('type="password"');
  expect(html).not.toContain('src="data:');
});

it("uses only the local media proxy path and rejects mismatched download URLs", () => {
  expect(
    mediaDownloadPath(
      "https://configured.example/_media/media.palomar.1?expires=123&signature=abc",
      media.id,
    ),
  ).toBe("/_media/media.palomar.1?expires=123&signature=abc");
  for (const value of [
    null,
    "/relative",
    "https://example.com/other",
    "https://example.com/_media/other",
    "file:///_media/media.palomar.1",
  ]) {
    expect(() => mediaDownloadPath(value, media.id)).toThrow();
  }
});
