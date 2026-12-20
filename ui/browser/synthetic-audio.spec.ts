import { expect, test } from "@playwright/test";
import { readFile } from "node:fs/promises";

// Explicit diagnostic: host ICE/audio support depends on the browser environment.
test.skip(
  process.env.PALOMAR_AUDIO_PROOF !== "1",
  "Set PALOMAR_AUDIO_PROOF=1 for the synthetic transport diagnostic",
);

test("two local peers decode an Opus tone and release all media resources", async ({
  page,
}, testInfo) => {
  await page.setContent('<button type="button">Start synthetic audio</button>');
  const module = await readFile(
    new URL("./fixtures/call-audio-proof.js", import.meta.url),
    "utf8",
  );
  await page.addScriptTag({
    content: module.replace(
      "export async function",
      "window.startAudioProof = async function",
    ),
  });
  await page.evaluate(() => {
    document.querySelector("button")!.addEventListener("click", () => {
      // @ts-expect-error Diagnostic browser fixture, intentionally outside the app.
      window.proofReady = window.startAudioProof().then((proof) => {
        window.proof = proof;
      });
    });
  });
  await page.getByRole("button").click();
  // @ts-expect-error Diagnostic fixture.
  await page.evaluate(() => window.proofReady);
  try {
    await expect
      .poll(
        async () =>
          page.evaluate(async () => {
            // @ts-expect-error Diagnostic fixture.
            const value = await window.proof.measure();
            return (
              value.bytes > 0 &&
              value.samples > 0 &&
              value.rms > 0.05 &&
              Math.abs(value.frequency - 440) < 20 &&
              value.codec?.toLowerCase() === "audio/opus"
            );
          }),
        { timeout: 10000 },
      )
      .toBe(true);
    // @ts-expect-error Diagnostic fixture.
    const measurement = await page.evaluate(() => window.proof.measure());
    await testInfo.attach("decoded-audio", {
      body: JSON.stringify(measurement, null, 2),
      contentType: "application/json",
    });
  } finally {
    // @ts-expect-error Diagnostic fixture.
    await page.evaluate(() => window.proof.close());
  }
  // @ts-expect-error Diagnostic fixture.
  expect(await page.evaluate(() => window.proof.resources())).toEqual({
    peers: ["closed", "closed"],
    tracks: ["ended", "ended"],
    contexts: ["closed", "closed"],
  });
  await expect(
    page.evaluate(async () => {
      // @ts-expect-error Diagnostic fixture.
      await window.startAudioProof({ codec: "audio/unsupported-proof-codec" });
    }),
  ).rejects.toThrow("Requested audio codec is unavailable");
});

test("transport bytes alone do not establish audible decoded content", async ({
  page,
}) => {
  await page.setContent('<button type="button">Start silent audio</button>');
  const module = await readFile(
    new URL("./fixtures/call-audio-proof.js", import.meta.url),
    "utf8",
  );
  await page.addScriptTag({
    content: module.replace(
      "export async function",
      "window.startAudioProof = async function",
    ),
  });
  await page.evaluate(() => {
    document.querySelector("button")!.addEventListener("click", () => {
      // @ts-expect-error Diagnostic fixture.
      window.proofReady = window
        .startAudioProof({ tone: false })
        .then((proof) => {
          window.proof = proof;
        });
    });
  });
  await page.getByRole("button").click();
  // @ts-expect-error Diagnostic fixture.
  await page.evaluate(() => window.proofReady);
  try {
    await expect
      .poll(
        async () =>
          page.evaluate(async () => {
            // @ts-expect-error Diagnostic fixture.
            const value = await window.proof.measure();
            return value.bytes > 0 && value.samples > 0 && value.rms < 0.001;
          }),
        { timeout: 10000 },
      )
      .toBe(true);
  } finally {
    // @ts-expect-error Diagnostic fixture.
    await page.evaluate(() => window.proof.close());
  }
});

test("cancelling a negotiated proof closes both peers and audio contexts", async ({
  page,
}) => {
  await page.setContent(
    '<button type="button">Start cancellable audio</button>',
  );
  const module = await readFile(
    new URL("./fixtures/call-audio-proof.js", import.meta.url),
    "utf8",
  );
  await page.addScriptTag({
    content: module.replace(
      "export async function",
      "window.startAudioProof = async function",
    ),
  });
  await page.evaluate(() => {
    document.querySelector("button")!.addEventListener("click", () => {
      const controller = new AbortController();
      // @ts-expect-error Diagnostic browser fixture.
      window.proofReady = window
        .startAudioProof({ signal: controller.signal })
        .then(async (proof) => {
          controller.abort();
          await proof.close();
          // @ts-expect-error Diagnostic browser fixture.
          window.proof = proof;
        });
    });
  });
  await page.getByRole("button").click();
  // @ts-expect-error Diagnostic browser fixture.
  await page.evaluate(() => window.proofReady);
  // @ts-expect-error Diagnostic browser fixture.
  expect(await page.evaluate(() => window.proof.resources())).toEqual({
    peers: ["closed", "closed"],
    tracks: ["ended", "ended"],
    contexts: ["closed", "closed"],
  });
});
