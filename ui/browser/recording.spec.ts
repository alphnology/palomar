import { expect, test, type Page } from "@playwright/test";
import { preparePage, useSnapshot } from "./fixture-app.ts";
import { snapshot } from "../src/test/fixtures.ts";

test.beforeEach(async ({ page }) => {
  await preparePage(page);
  await useSnapshot(page, snapshot);
});
async function microphone(
  page: Page,
  mode: "tone" | "denied" | "deferred" | "unsupported" = "tone",
) {
  await page.addInitScript((mode) => {
    const state = { opened: 0, closed: 0, chunks: 0 };
    Object.assign(window, { recordingTest: state });
    const open = async () => {
      // Render the synthetic feed without requiring an OS audio output device.
      // The pinned DOM types do not yet declare Chromium's silent sink option.
      const options: AudioContextOptions & { sinkId: { type: "none" } } = {
        sinkId: { type: "none" },
      };
      const context = new AudioContext(options);
      const oscillator = context.createOscillator();
      const destination = context.createMediaStreamDestination();
      oscillator.connect(destination);
      oscillator.start();
      await context.resume();
      for (const track of destination.stream.getTracks()) {
        const stop = track.stop.bind(track);
        track.stop = () => {
          state.closed += 1;
          stop();
          oscillator.stop();
          void context.close();
        };
      }
      return destination.stream;
    };
    Object.defineProperty(navigator, "mediaDevices", {
      configurable: true,
      value: {
        getUserMedia: async () => {
          state.opened += 1;
          if (mode === "denied")
            throw new DOMException("denied", "NotAllowedError");
          if (mode === "deferred")
            return new Promise<MediaStream>((resolve) => {
              Object.assign(window, {
                resolveMicrophone: async () => resolve(await open()),
              });
            });
          return open();
        },
      },
    });
    const start = MediaRecorder.prototype.start;
    MediaRecorder.prototype.start = function (slice?: number) {
      this.addEventListener("dataavailable", (event) => {
        if (event.data.size) state.chunks += 1;
      });
      start.call(this, slice);
    };
    if (mode === "unsupported") MediaRecorder.isTypeSupported = () => false;
  }, mode);
}
async function recorder(page: Page) {
  await page.goto("/simulator");
  const control = page.locator(".audio-recorder").first();
  await control.locator("summary").click();
  return { control };
}
async function ready(page: Page) {
  const { control } = await recorder(page);
  await control.getByRole("button", { name: "Start recording" }).click();
  await expect(control.getByRole("status")).toHaveText("Recording…");
  await expect
    .poll(() =>
      page.evaluate(
        () =>
          (window as unknown as { recordingTest: { chunks: number } })
            .recordingTest.chunks,
      ),
    )
    .toBeGreaterThan(0);
  await control.getByRole("button", { name: "Stop recording" }).click();
  await expect(control.getByLabel("Recorded audio preview")).toBeVisible();
  return control;
}
test("records actual browser MP4, previews, uploads and sends basic audio to the selected owner", async ({
  page,
}) => {
  await microphone(page);
  let uploaded = false;
  const sends: unknown[] = [];
  await page.route("**/_palomar/media?*", async (route) => {
    expect(
      new URL(route.request().url()).searchParams.get("phone_number_id"),
    ).toBe("1000000000000201");
    const bytes = route.request().postDataBuffer()!;
    expect(bytes.includes(Buffer.from("audio/mp4"))).toBe(true);
    expect(bytes.includes(Buffer.from("ftyp"))).toBe(true);
    uploaded = true;
    await route.fulfill({ json: { id: "recorded-media" } });
  });
  await page.route(
    "**/_palomar/sessions/15551230001/messages",
    async (route) => {
      sends.push(route.request().postDataJSON());
      await route.fulfill({ json: { messages: [{ id: "recorded-message" }] } });
    },
  );
  const control = await ready(page);
  expect(uploaded).toBe(false);
  await control
    .getByRole("button", { name: "Send recording", exact: true })
    .click();
  await expect.poll(() => sends.length).toBe(1);
  expect(sends[0]).toEqual({
    messaging_product: "whatsapp",
    recipient_type: "individual",
    to: "15551230001",
    type: "audio",
    audio: { id: "recorded-media", voice: false },
    phone_number_id: "1000000000000201",
  });
  await expect(control.getByLabel("Recorded audio preview")).toHaveCount(0);
  expect(
    await page.evaluate(
      () =>
        (window as unknown as { recordingTest: { closed: number } })
          .recordingTest.closed,
    ),
  ).toBe(1);
});
test("permission denial is explicit and unsupported codecs never open the microphone", async ({
  page,
}) => {
  await microphone(page, "denied");
  const { control } = await recorder(page);
  await control.getByRole("button", { name: "Start recording" }).click();
  await expect(control.getByRole("alert")).toContainText(
    "permission was denied",
  );
  await expect(
    control.getByRole("button", { name: "Send recording", exact: true }),
  ).toHaveCount(0);
});
test("unsupported encoding is shown before requesting permission", async ({
  page,
}) => {
  await microphone(page, "unsupported");
  const { control } = await recorder(page);
  await expect(
    control.getByRole("button", { name: "Start recording" }),
  ).toBeDisabled();
  expect(
    await page.evaluate(
      () =>
        (window as unknown as { recordingTest: { opened: number } })
          .recordingTest.opened,
    ),
  ).toBe(0);
});
test("cancelling pending permission closes a late stream without retaining audio", async ({
  page,
}) => {
  await microphone(page, "deferred");
  const { control } = await recorder(page);
  await control.getByRole("button", { name: "Start recording" }).click();
  await expect(control.getByRole("status")).toContainText("permission");
  await control.getByRole("button", { name: "Discard recording" }).click();
  await page.evaluate(async () => {
    await (
      window as unknown as { resolveMicrophone: () => Promise<void> }
    ).resolveMicrophone();
  });
  await expect
    .poll(() =>
      page.evaluate(
        () =>
          (window as unknown as { recordingTest: { closed: number } })
            .recordingTest.closed,
      ),
    )
    .toBe(1);
  await expect(control.getByLabel("Recorded audio preview")).toHaveCount(0);
});
test("reset closes recording tracks and does not send into the replacement state", async ({
  page,
}) => {
  await microphone(page);
  const { control } = await recorder(page);
  let sends = 0;
  await page.route("**/_palomar/sessions/*/messages", async (route) => {
    sends++;
    await route.fulfill({ json: {} });
  });
  await control.getByRole("button", { name: "Start recording" }).click();
  await expect(control.getByRole("status")).toHaveText("Recording…");
  await page.evaluate(
    (state) =>
      window.dispatchEvent(
        new CustomEvent("palomar:fixture-event", {
          detail: JSON.stringify({
            id: 2,
            type: "snapshot",
            data: { state, missed_events: 0 },
          }),
        }),
      ),
    snapshot,
  );
  await expect
    .poll(() =>
      page.evaluate(
        () =>
          (window as unknown as { recordingTest: { closed: number } })
            .recordingTest.closed,
      ),
    )
    .toBe(1);
  expect(sends).toBe(0);
  await expect(page.getByLabel("Recorded audio preview")).toHaveCount(0);
});
test("a failed upload preserves preview for an explicit retry", async ({
  page,
}) => {
  await microphone(page);
  let uploads = 0;
  let sends = 0;
  await page.route("**/_palomar/media?*", async (route) => {
    uploads++;
    await route.fulfill(
      uploads === 1
        ? { status: 500, json: { error: { message: "Upload failed" } } }
        : { json: { id: "recorded-media" } },
    );
  });
  await page.route(
    "**/_palomar/sessions/15551230001/messages",
    async (route) => {
      sends++;
      await route.fulfill({ json: {} });
    },
  );
  const control = await ready(page);
  await control
    .getByRole("button", { name: "Send recording", exact: true })
    .click();
  await expect(control.getByRole("alert")).toContainText("retry");
  await expect(control.getByLabel("Recorded audio preview")).toBeVisible();
  expect(sends).toBe(0);
  await control
    .getByRole("button", { name: "Send recording", exact: true })
    .click();
  await expect.poll(() => sends).toBe(1);
  expect(uploads).toBe(2);
});
test("mobile recorder preview and cancellation remain keyboard accessible", async ({
  page,
}, testInfo) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await microphone(page);
  const control = await ready(page);
  await control.getByRole("button", { name: "Discard recording" }).focus();
  await page.keyboard.press("Enter");
  await expect(control.getByLabel("Recorded audio preview")).toHaveCount(0);
  await expect(
    control.getByRole("button", { name: "Start recording" }),
  ).toBeVisible();
  await page.screenshot({
    path: testInfo.outputPath("recorder-mobile.png"),
    fullPage: true,
  });
});

test("reset during upload prevents a delayed response from sending into the new conversation", async ({
  page,
}) => {
  await microphone(page);
  let finish!: () => void;
  let uploaded = false;
  let sends = 0;
  await page.route("**/_palomar/media?*", async (route) => {
    uploaded = true;
    await new Promise<void>((resolve) => {
      finish = resolve;
    });
    await route.fulfill({ json: { id: "old-recording" } }).catch(() => {});
  });
  await page.route(
    "**/_palomar/sessions/15551230001/messages",
    async (route) => {
      sends += 1;
      await route.fulfill({ json: {} });
    },
  );
  const control = await ready(page);
  await control
    .getByRole("button", { name: "Send recording", exact: true })
    .click();
  await expect.poll(() => uploaded).toBe(true);
  await page.evaluate(
    (state) =>
      window.dispatchEvent(
        new CustomEvent("palomar:fixture-event", {
          detail: JSON.stringify({
            id: 2,
            type: "snapshot",
            data: { state, missed_events: 0 },
          }),
        }),
      ),
    snapshot,
  );
  await expect(control.locator("summary")).toBeVisible();
  await control.locator("summary").click();
  finish();
  await expect(
    control.getByRole("button", { name: "Start recording" }),
  ).toBeVisible();
  expect(sends).toBe(0);
  await expect(page.getByLabel("Recorded audio preview")).toHaveCount(0);
});
