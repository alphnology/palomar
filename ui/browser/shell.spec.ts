import { expect, test, type Page } from "@playwright/test";
import { readFile } from "node:fs/promises";
import { execFileSync } from "node:child_process";
import { createHmac } from "node:crypto";
import { resolve, sep } from "node:path";
import {
  sample as flowSample,
  endpointSample,
} from "../src/features/flows/sample.ts";
import { scaledSnapshot, snapshot } from "../src/test/fixtures.ts";
import type {
  Snapshot,
  Template,
  Media,
  Message,
  Webhook,
} from "../src/protocol.ts";

// Stable snapshots keep form tests connected; real SSE ordering is covered in Rust.
async function useSnapshot(page: Page, state: Snapshot) {
  await page.addInitScript((state) => {
    class FixtureSource {
      readyState = 1;
      onopen: ((event: Event) => void) | null = null;
      onerror: ((event: Event) => void) | null = null;
      onmessage: ((event: MessageEvent<string>) => void) | null = null;
      receive = (event: Event) =>
        this.onmessage?.(
          new MessageEvent("message", {
            data: (event as CustomEvent<string>).detail,
          }),
        );
      constructor(url: string | URL) {
        if (
          new URL(String(url), window.location.href).pathname !==
          "/_palomar/events"
        )
          throw new Error("The UI must connect to /_palomar/events.");
        window.addEventListener("palomar:fixture-event", this.receive);
        setTimeout(() => {
          this.onopen?.(new Event("open"));
          this.onmessage?.(
            new MessageEvent("message", {
              data: JSON.stringify({
                id: 1,
                type: "snapshot",
                data: { state, missed_events: 0 },
              }),
            }),
          );
        }, 0);
      }
      close() {
        window.removeEventListener("palomar:fixture-event", this.receive);
        this.readyState = 2;
      }
    }
    globalThis.EventSource = FixtureSource as unknown as typeof EventSource;
  }, state);
}

test.beforeEach(async ({ page }) => {
  page.on("request", (request) => {
    expect(
      new URL(request.url()).pathname.startsWith("/_emulator/"),
      "UI requests must use the new control namespace",
    ).toBe(false);
  });
  const dist = resolve("dist");
  await page.route("**/*", async (route) => {
    const url = new URL(route.request().url());
    if (url.pathname === "/_palomar/events") {
      const state = {
        ...snapshot,
        requests: [
          {
            id: "palomar-0000000000000001",
            waba_id: "1000000000000101",
            method: "GET",
            route: "/{version}/{id}",
            status: 200,
          },
        ],
      };
      await route.fulfill({
        status: 200,
        contentType: "text/event-stream",
        body: `retry: 1500\nid: 1\ndata: ${JSON.stringify({ id: 1, type: "snapshot", data: { state, missed_events: 0 } })}\n\n`,
      });
      return;
    }
    if (
      url.pathname === "/_palomar/webhook-fields" &&
      route.request().method() === "GET"
    ) {
      await route.fulfill({
        status: 200,
        contentType: "application/json",
        body: await readFile(
          resolve("../tests/fixtures/webhook-fields.json"),
          "utf8",
        ),
      });
      return;
    }
    if (
      url.pathname.endsWith("/whatsapp_business_encryption") &&
      route.request().method() === "GET"
    ) {
      await route.fulfill({ status: 200, json: { data: [] } });
      return;
    }
    if (url.pathname === "/_palomar/credentials") {
      await route.fulfill({ status: 200, json: { data: [] } });
      return;
    }
    if (url.pathname === "/_palomar/reset") {
      expect(route.request().method()).toBe("POST");
      await route.fulfill({ status: 200, json: { success: true } });
      return;
    }
    const file =
      url.pathname.startsWith("/assets/") ||
      url.pathname.startsWith("/fonts/") ||
      url.pathname.endsWith(".svg")
        ? resolve(dist, `.${url.pathname}`)
        : resolve(dist, "index.html");
    if (!file.startsWith(dist + sep)) {
      await route.abort();
      return;
    }
    const contentType = file.endsWith(".woff2")
      ? "font/woff2"
      : file.endsWith(".txt")
        ? "text/plain"
        : file.endsWith(".js")
          ? "text/javascript"
          : file.endsWith(".css")
            ? "text/css"
            : file.endsWith(".svg")
              ? "image/svg+xml"
              : "text/html";
    await route.fulfill({
      status: 200,
      contentType,
      body: await readFile(file),
    });
  });
});

test("portal shows resources and completed requests", async ({ page }) => {
  const errors: string[] = [];
  page.on("pageerror", (error) => errors.push(error.message));
  await page.goto("/portal");
  await expect(
    page.getByRole("heading", { name: "Emulator Business", level: 1 }),
  ).toBeVisible();
  await expect(
    page.getByText("1000000000000101", { exact: true }),
  ).toBeVisible();
  await page.getByRole("link", { name: "API log", exact: true }).click();
  await expect(
    page.getByRole("cell", { name: "/{version}/{id}", exact: true }),
  ).toBeVisible();
  await expect(
    page.getByRole("link", { name: "User simulator", exact: true }),
  ).toBeVisible();
  expect(errors).toEqual([]);
  await page.screenshot({
    path: "../local/portal-preview.png",
    fullPage: true,
  });
});

test("overview curl example expands the configured token in strict mode", async ({
  page,
}) => {
  await useSnapshot(page, {
    ...snapshot,
    settings: { ...snapshot.settings, auth_mode: "strict" },
  });
  await page.goto("/portal");
  await expect(page.locator(".connect-note code")).toHaveText(
    "export TOKEN=<token>",
  );
  const snippet = await page.locator(".resource--snippet code").textContent();
  expect(snippet).not.toBeNull();
  // Capture shell arguments without making a network request.
  const args = execFileSync(
    "/bin/sh",
    ["-c", `curl() { printf '%s\\n' "$@"; }\n${snippet}`],
    { encoding: "utf8", env: { TOKEN: "review-example-token" } },
  ).split("\n");
  expect(args).toContain("Authorization: Bearer review-example-token");
});

test("simulator shows both seeded phones and filters by user", async ({
  page,
}) => {
  await page.goto("/simulator");
  await expect(
    page.getByRole("article", { name: "Ana's simulated phone" }),
  ).toBeVisible();
  await expect(
    page.getByRole("article", { name: "Ben's simulated phone" }),
  ).toBeVisible();
  await expect(
    page.getByRole("button", { name: "Send as Ana" }).first(),
  ).toBeDisabled();
  await page.screenshot({
    path: "../local/simulator-preview.png",
    fullPage: true,
  });
  await page.getByRole("button", { name: /Ana.*15551230001/ }).click();
  await expect(
    page.getByRole("article", { name: "Ben's simulated phone" }),
  ).toHaveCount(0);
});

test("portal remains usable at a mobile viewport", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto("/portal");
  await expect(
    page.getByRole("heading", { name: "Emulator Business", level: 1 }),
  ).toBeVisible();
  await expect(
    page.getByText("1000000000000101", { exact: true }),
  ).toBeVisible();
  expect(
    await page.evaluate(
      () => document.documentElement.scrollWidth <= window.innerWidth,
    ),
  ).toBe(true);
  await page.screenshot({
    path: "../local/portal-mobile-preview.png",
    fullPage: true,
  });
});

test("theme switch pins light or dark and returns to the system", async ({
  page,
}) => {
  await page.emulateMedia({ colorScheme: "dark" });
  await page.goto("/portal");
  const root = page.locator("html");
  const theme = page.getByRole("group", { name: "Theme" });
  await expect(root).toHaveAttribute("data-theme", "dark");
  await expect(theme.getByRole("button", { name: "System" })).toHaveAttribute(
    "aria-pressed",
    "true",
  );
  const surface = () =>
    page.evaluate(
      () => getComputedStyle(document.documentElement).backgroundColor,
    );
  const dark = await surface();

  await theme.getByRole("button", { name: "Light" }).click();
  await expect(root).toHaveAttribute("data-theme", "light");
  expect(await surface()).not.toBe(dark);
  // The choice survives a reload and reaches the standalone chat page.
  await page.goto("/simulator/users/15551230001");
  await expect(root).toHaveAttribute("data-theme", "light");
  await expect(
    page
      .getByRole("group", { name: "Theme" })
      .getByRole("button", { name: "Light" }),
  ).toHaveAttribute("aria-pressed", "true");

  await page
    .getByRole("group", { name: "Theme" })
    .getByRole("button", { name: "System" })
    .click();
  await expect(root).toHaveAttribute("data-theme", "dark");
  await page.emulateMedia({ colorScheme: "light" });
  await expect(root).toHaveAttribute("data-theme", "light");
  expect(
    await page.evaluate(() => localStorage.getItem("palomar-theme")),
  ).toBeNull();
});

test("portal sends approved templates with positional parameters", async ({
  page,
}) => {
  const template: Template = {
    waba_id: "1000000000000101",
    id: "2000000000000001",
    name: "hello_world",
    language: "en_US",
    category: "UTILITY",
    parameter_format: "POSITIONAL",
    status: "APPROVED",
    rejected_reason: null,
    components: [
      { type: "BODY", text: "Hello {{1}}", example: { body_text: [["Ana"]] } },
    ],
  };
  await useSnapshot(page, {
    ...snapshot,
    data: { ...snapshot.data, templates: { [template.id]: template } },
  });
  let submitted = false;
  await page.route("**/v26.0/1000000000000201/messages", async (route) => {
    expect(route.request().method()).toBe("POST");
    expect(route.request().headers().authorization).toBe(
      "Bearer EMULATOR_TOKEN",
    );
    expect(route.request().postDataJSON()).toEqual({
      messaging_product: "whatsapp",
      recipient_type: "individual",
      to: "15551230001",
      type: "template",
      template: {
        name: "hello_world",
        language: { code: "en_US" },
        components: [
          { type: "body", parameters: [{ type: "text", text: "<Ana>" }] },
        ],
      },
    });
    submitted = true;
    await route.fulfill({
      status: 200,
      json: {
        messaging_product: "whatsapp",
        contacts: [{ input: "15551230001", wa_id: "15551230001" }],
        messages: [{ id: "wamid.example" }],
      },
    });
  });
  await page.goto("/portal/wabas/1000000000000101/templates");
  // The send section opens on its own once an approved template exists.
  await expect(
    page.getByLabel("Body variable 1", { exact: true }),
  ).toBeVisible();
  await page.getByLabel("Body variable 1", { exact: true }).fill("<Ana>");
  await expect(page.getByLabel("Template send preview")).toContainText(
    "Hello <Ana>",
  );
  await page
    .getByRole("button", { name: "Send template message", exact: true })
    .click();
  await expect(
    page.getByText(
      "Template message accepted. Watch the simulator and webhook journal for delivery.",
    ),
  ).toBeVisible();
  expect(submitted).toBe(true);
});

test("portal uploads a media header example without overwriting newer edits", async ({
  page,
}) => {
  await useSnapshot(page, snapshot);
  let completeUpload!: () => void;
  const uploadReady = new Promise<void>((resolve) => {
    completeUpload = resolve;
  });
  let enteredUpload!: () => void;
  const uploadStarted = new Promise<void>((resolve) => {
    enteredUpload = resolve;
  });
  await page.route("**/v26.0/1000000000000001/uploads?*", async (route) => {
    const url = new URL(route.request().url());
    expect(url.searchParams.get("file_type")).toBe("image/png");
    expect(url.searchParams.get("file_length")).toBe("12");
    enteredUpload();
    await uploadReady;
    await route.fulfill({ status: 200, json: { id: "upload:session.1" } });
  });
  await page.route("**/v26.0/upload:session.1", async (route) => {
    expect(route.request().headers().authorization).toBe(
      "OAuth EMULATOR_TOKEN",
    );
    expect(route.request().headers().file_offset).toBe("0");
    await route.fulfill({ status: 200, json: { h: "4::handle.1" } });
  });
  let created = false;
  await page.route(
    "**/v26.0/1000000000000101/message_templates",
    async (route) => {
      expect(route.request().postDataJSON().components[0]).toEqual({
        type: "HEADER",
        format: "IMAGE",
        example: { header_handle: ["4::handle.1"] },
      });
      expect(route.request().postDataJSON().components[1].text).toBe(
        "Newer body edit",
      );
      created = true;
      await route.fulfill({
        status: 200,
        json: {
          id: "2000000000000009",
          status: "PENDING",
          category: "UTILITY",
        },
      });
    },
  );
  await page.goto("/portal/wabas/1000000000000101/templates");
  await page.getByLabel("Template name", { exact: true }).fill("order_image");
  await page
    .getByRole("textbox", { name: "Body", exact: true })
    .fill("Your order is ready.");
  await page
    .getByRole("combobox", { name: "Header type", exact: true })
    .selectOption("IMAGE");
  await page.getByLabel("Header example file", { exact: true }).setInputFiles({
    name: "header.png",
    mimeType: "image/png",
    buffer: Buffer.from("\x89PNG\r\n\x1a\nabcd", "latin1"),
  });
  await expect(
    page.getByText("Uploading the example file…", { exact: true }),
  ).toBeVisible();
  await uploadStarted;
  await page
    .getByRole("textbox", { name: "Body", exact: true })
    .fill("Newer body edit");
  completeUpload();
  await expect(
    page.getByLabel("Header upload handle", { exact: true }),
  ).toHaveValue("4::handle.1");
  await expect(
    page.getByRole("textbox", { name: "Body", exact: true }),
  ).toHaveValue("Newer body edit");
  await page
    .getByRole("button", { name: "Create template", exact: true })
    .click();
  await expect.poll(() => created).toBe(true);
});

for (const headerFormat of ["VIDEO", "TEXT", "LOCATION"]) {
  test(`a header upload discarded after switching to ${headerFormat} is reported`, async ({
    page,
  }) => {
    await useSnapshot(page, snapshot);
    let completeUpload!: () => void;
    const uploadReady = new Promise<void>((resolve) => {
      completeUpload = resolve;
    });
    await page.route("**/v26.0/1000000000000001/uploads?*", async (route) => {
      await uploadReady;
      await route.fulfill({ status: 200, json: { id: "upload:session.1" } });
    });
    await page.route("**/v26.0/upload:session.1", (route) =>
      route.fulfill({ status: 200, json: { h: "4::handle.1" } }),
    );
    await page.goto("/portal/wabas/1000000000000101/templates");
    const headerType = page.getByRole("combobox", {
      name: "Header type",
      exact: true,
    });
    await headerType.selectOption("IMAGE");
    await page
      .getByLabel("Header example file", { exact: true })
      .setInputFiles({
        name: "header.png",
        mimeType: "image/png",
        buffer: Buffer.from("\x89PNG\r\n\x1a\nabcd", "latin1"),
      });
    await expect(
      page.getByText("Uploading the example file…", { exact: true }),
    ).toBeVisible();
    await headerType.selectOption(headerFormat);
    await expect(
      page.getByText("Uploading the example file…", { exact: true }),
    ).toBeVisible();
    completeUpload();
    await expect(
      page.getByText(
        "The header changed during the upload, so the file was not used. Upload it again.",
        { exact: true },
      ),
    ).toBeVisible();
    await headerType.selectOption("IMAGE");
    await expect(
      page.getByLabel("Header upload handle", { exact: true }),
    ).toHaveValue("");
  });
}

const uploaded: Media = {
  id: "media.palomar.1",
  phone_number_id: "1000000000000201",
  filename: "sample.txt",
  mime_type: "text/plain",
  sha256: "a".repeat(64),
  file_size: 10,
  created_at: "1700000000",
};

async function voiceChat(
  page: Page,
  options: {
    voice?: boolean;
    direction?: "inbound" | "outbound";
    online?: boolean;
  } = {},
) {
  const bytes = await readFile(resolve("browser/fixtures/voice.ogg"));
  const media = {
    ...uploaded,
    filename: "voice.ogg",
    mime_type: "audio/ogg",
    file_size: bytes.length,
  };
  const message: Message = {
    id: "wamid.voice.1",
    phone_number_id: uploaded.phone_number_id,
    wa_id: "15551230001",
    direction: options.direction ?? "outbound",
    body: "",
    status: "delivered",
    timestamp: "1700000000",
    error: null,
    callback_data: null,
    reply_to: null,
    media: {
      id: media.id,
      kind: "audio",
      filename: media.filename,
      mime_type: media.mime_type,
      sha256: media.sha256,
      file_size: media.file_size,
      voice: options.voice ?? true,
    },
  };
  const state: Snapshot = {
    ...snapshot,
    data: {
      ...snapshot.data,
      media: { [media.id]: media },
      messages: [message],
      sessions: {
        ...snapshot.data.sessions,
        "15551230001": {
          ...snapshot.data.sessions["15551230001"]!,
          online: options.online ?? true,
        },
      },
    },
  };
  await useSnapshot(page, state);
  await page.route("**/v26.0/media.palomar.1", (route) =>
    route.fulfill({
      json: {
        url: "http://palomar.test/_media/media.palomar.1?expires=123&signature=abc",
      },
    }),
  );
  await page.route(/\/_media\/media\.palomar\.1\?/, (route) =>
    route.fulfill({ contentType: "audio/ogg", body: bytes }),
  );
  return { message, state };
}

async function playVoice(page: Page) {
  await page
    .getByRole("button", { name: "Preview attachment", exact: true })
    .click();
  const audio = page.getByLabel("voice.ogg", { exact: true });
  await expect
    .poll(() => audio.evaluate((node) => (node as HTMLAudioElement).readyState))
    .toBeGreaterThanOrEqual(2);
  // Exercise native media controls with a real user gesture and decodable local audio.
  await audio.click({ position: { x: 25, y: 25 } });
  return audio;
}

test("voice playback reports the explicit conversation once and follows SSE receipts", async ({
  page,
}) => {
  const { message } = await voiceChat(page);
  let reports = 0;
  let release!: () => void;
  const response = new Promise<void>((resolve) => {
    release = resolve;
  });
  await page.route("**/_palomar/sessions/15551230001/play", async (route) => {
    reports++;
    expect(route.request().method()).toBe("POST");
    expect(route.request().postDataJSON()).toEqual({
      phone_number_id: message.phone_number_id,
      message_id: message.id,
    });
    await response;
    await route.fulfill({ json: { success: true, played: true } });
  });
  await page.goto("/simulator/users/15551230001?phone=1000000000000201");
  const audio = await playVoice(page);
  await expect.poll(() => reports).toBe(1);
  await audio.dispatchEvent("playing");
  await expect(page.locator(".status-played")).toHaveCount(0);
  release();
  // Receipt status is still delivered until an authoritative live update arrives.
  await expect(page.locator(".status-delivered")).toBeVisible();
  await page
    .getByRole("button", { name: "Close preview of voice.ogg" })
    .click();
  await page
    .getByRole("button", { name: "Preview attachment", exact: true })
    .click();
  await page.getByLabel("voice.ogg", { exact: true }).dispatchEvent("playing");
  expect(reports).toBe(1);
  for (const [id, status] of [
    [2, "read"],
    [3, "played"],
  ] as const) {
    await page.evaluate(
      ({ id, message }) =>
        window.dispatchEvent(
          new CustomEvent("palomar:fixture-event", {
            detail: JSON.stringify({
              id,
              type: "message_changed",
              data: message,
            }),
          }),
        ),
      { id, message: { ...message, status } },
    );
  }
  await expect(page.locator(".status-played")).toBeVisible();
  await page.screenshot({ path: test.info().outputPath("voice-played.png") });
  await page.getByLabel("voice.ogg", { exact: true }).dispatchEvent("playing");
  expect(reports).toBe(1);
});

test("voice playback errors require an explicit retry and accept an already-played response", async ({
  page,
}) => {
  await voiceChat(page);
  let reports = 0;
  await page.route("**/_palomar/sessions/15551230001/play", (route) => {
    reports++;
    return reports === 1
      ? route.fulfill({
          status: 503,
          json: { error: { message: "Try again later" } },
        })
      : route.fulfill({ json: { success: true, played: false } });
  });
  await page.goto("/simulator/users/15551230001?phone=1000000000000201");
  const audio = await playVoice(page);
  await expect(page.getByRole("alert")).toContainText("Try again later");
  await page.screenshot({
    path: test.info().outputPath("voice-report-error.png"),
  });
  await audio.dispatchEvent("playing");
  expect(reports).toBe(1);
  await page.getByRole("button", { name: "Retry playback report" }).click();
  await expect(page.getByRole("alert")).toHaveCount(0);
  await audio.dispatchEvent("playing");
  expect(reports).toBe(2);
});

for (const options of [
  { voice: false },
  { direction: "inbound" as const },
  { online: false },
]) {
  test(`audio preview has no playback write for ${JSON.stringify(options)}`, async ({
    page,
  }) => {
    await voiceChat(page, options);
    let reports = 0;
    await page.route("**/_palomar/sessions/*/play", (route) => {
      reports++;
      return route.fulfill({ json: { success: true, played: true } });
    });
    await page.goto("/simulator/users/15551230001?phone=1000000000000201");
    const audio = await playVoice(page);
    await expect
      .poll(() => audio.evaluate((node) => (node as HTMLAudioElement).paused))
      .toBe(false);
    await audio.dispatchEvent("playing");
    expect(reports).toBe(0);
  });
}

test("reset discards a pending playback failure and permits reports in the new history", async ({
  page,
}) => {
  const { state } = await voiceChat(page);
  let reports = 0;
  let release!: () => void;
  const pending = new Promise<void>((resolve) => {
    release = resolve;
  });
  await page.route("**/_palomar/sessions/15551230001/play", async (route) => {
    reports++;
    if (reports === 1) {
      await pending;
      await route.fulfill({
        status: 503,
        json: { error: { message: "Old history failure" } },
      });
    } else await route.fulfill({ json: { success: true, played: true } });
  });
  await page.goto("/simulator/users/15551230001?phone=1000000000000201");
  await playVoice(page);
  await expect.poll(() => reports).toBe(1);
  await page.evaluate(
    (state) =>
      window.dispatchEvent(
        new CustomEvent("palomar:fixture-event", {
          detail: JSON.stringify({ id: 2, type: "state_reset", data: state }),
        }),
      ),
    state,
  );
  release();
  await expect(
    page.getByRole("button", { name: "Preview attachment", exact: true }),
  ).toBeVisible();
  await playVoice(page);
  await expect.poll(() => reports).toBe(2);
  await expect(page.getByRole("alert")).toHaveCount(0);
});

test("changing users discards a pending voice playback failure", async ({
  page,
}) => {
  await voiceChat(page);
  let release!: () => void;
  let requested = false;
  const pending = new Promise<void>((resolve) => {
    release = resolve;
  });
  await page.route("**/_palomar/sessions/15551230001/play", async (route) => {
    requested = true;
    await pending;
    await route.fulfill({
      status: 503,
      json: { error: { message: "Previous user failure" } },
    });
  });
  await page.goto("/simulator/users/15551230001?phone=1000000000000201");
  await playVoice(page);
  await expect.poll(() => requested).toBe(true);
  // Client-side navigation unmounts Ana's view without replacing the fixture source.
  await page.evaluate(() => {
    window.history.pushState(
      null,
      "",
      "/simulator/users/15551230002?phone=1000000000000201",
    );
    window.dispatchEvent(new PopStateEvent("popstate"));
  });
  await expect(
    page.getByRole("textbox", { name: "Message from Ben" }),
  ).toBeVisible();
  release();
  await expect(page.getByRole("alert")).toHaveCount(0);
  await expect(page.getByLabel("voice.ogg", { exact: true })).toHaveCount(0);
});

test("portal inspection does not report simulated voice playback", async ({
  page,
}) => {
  await voiceChat(page);
  let reports = 0;
  await page.route("**/_palomar/sessions/*/play", (route) => {
    reports++;
    return route.fulfill({ json: { success: true, played: true } });
  });
  await page.goto("/portal/wabas/1000000000000101/messages");
  await expect(page.getByRole("table")).toContainText("voice.ogg");
  expect(reports).toBe(0);
});

test("portal sends uploaded media IDs with captions and document filenames", async ({
  page,
}) => {
  await useSnapshot(page, {
    ...snapshot,
    data: { ...snapshot.data, media: { [uploaded.id]: uploaded } },
  });
  let submitted = false;
  await page.route("**/v26.0/1000000000000201/messages", async (route) => {
    expect(route.request().headers().authorization).toBe(
      "Bearer EMULATOR_TOKEN",
    );
    expect(route.request().postDataJSON()).toEqual({
      messaging_product: "whatsapp",
      recipient_type: "individual",
      to: "15551230001",
      type: "document",
      document: {
        id: uploaded.id,
        caption: "<caption>",
        filename: "renamed.txt",
      },
    });
    submitted = true;
    await route.fulfill({
      status: 200,
      json: { messages: [{ id: "wamid.media" }] },
    });
  });
  await page.goto("/portal/wabas/1000000000000101/media");
  await page.getByText("Send uploaded media", { exact: true }).click();
  await page
    .getByRole("group", { name: "Uploaded media", exact: true })
    .getByRole("radio", { name: /sample\.txt/ })
    .check();
  await page.getByLabel("Media caption", { exact: true }).fill("<caption>");
  await page
    .getByLabel("Document filename (optional)", { exact: true })
    .fill("renamed.txt");
  await page
    .getByRole("button", { name: "Send media message", exact: true })
    .click();
  await expect(
    page.getByText(
      "Media message accepted. Watch delivery in the simulator and webhook journal.",
    ),
  ).toBeVisible();
  expect(submitted).toBe(true);
});

test("portal media upload accepts a dropped file and prefills its type", async ({
  page,
}) => {
  await useSnapshot(page, snapshot);
  let uploaded = false;
  await page.route("**/v26.0/1000000000000201/media", async (route) => {
    const body = route.request().postDataBuffer()?.toString() ?? "";
    expect(body).toContain('filename="dropped.json"');
    expect(body).toContain('{"hello":"palomar"}');
    expect(body).toContain("application/json");
    uploaded = true;
    await route.fulfill({ status: 200, json: { id: "media.palomar.9" } });
  });
  await page.goto("/portal/wabas/1000000000000101/media");
  const upload = page.getByRole("button", { name: "Upload media" });
  await expect(upload).toBeDisabled();
  const zone = page.locator(".dropzone");
  const files = await page.evaluateHandle(() => {
    const transfer = new DataTransfer();
    transfer.items.add(
      new File(['{"hello":"palomar"}'], "dropped.json", {
        type: "application/json",
      }),
    );
    transfer.items.add(new File(["x"], "extra.txt", { type: "text/plain" }));
    return transfer;
  });
  await zone.dispatchEvent("drop", { dataTransfer: files });
  await expect(page.getByRole("alert")).toHaveText("Drop one file at a time.");
  const single = await page.evaluateHandle(() => {
    const transfer = new DataTransfer();
    transfer.items.add(
      new File(['{"hello":"palomar"}'], "dropped.json", {
        type: "application/json",
      }),
    );
    return transfer;
  });
  await zone.dispatchEvent("dragenter", { dataTransfer: single });
  await expect(zone).toHaveClass(/is-over/);
  await zone.dispatchEvent("drop", { dataTransfer: single });
  await expect(zone).toContainText("dropped.json");
  await expect(zone).toContainText("19 B · application/json");
  await expect(page.getByLabel("MIME type", { exact: true })).toHaveValue(
    "application/json",
  );
  await upload.click();
  await expect(
    page.getByText(
      "Media uploaded. Use this media ID in Graph sends; files are kept until deletion or reset.",
    ),
  ).toBeVisible();
  expect(uploaded).toBe(true);
  await expect(zone).toContainText("Drop a file here");
});

test("portal media upload still opens the native file picker", async ({
  page,
}) => {
  await useSnapshot(page, snapshot);
  await page.goto("/portal/wabas/1000000000000101/media");
  await page.getByLabel("File", { exact: true }).setInputFiles({
    name: "picked.txt",
    mimeType: "text/plain",
    buffer: Buffer.from("picked"),
  });
  await expect(page.locator(".dropzone")).toContainText("picked.txt");
  await page.getByRole("button", { name: "Remove picked.txt" }).click();
  await expect(page.locator(".dropzone")).toContainText("Drop a file here");
  await expect(page.getByLabel("MIME type", { exact: true })).toHaveValue("");
});

test("creating a simulated user preserves edits made while the request is pending", async ({
  page,
}) => {
  await useSnapshot(page, snapshot);
  let release!: () => void;
  const responseReady = new Promise<void>((resolve) => {
    release = resolve;
  });
  let entered!: () => void;
  const requestStarted = new Promise<void>((resolve) => {
    entered = resolve;
  });
  await page.route("**/_palomar/sessions", async (route) => {
    expect(route.request().postDataJSON()).toEqual({
      wa_id: "15551230003",
      name: "First user",
    });
    entered();
    await responseReady;
    await route.fulfill({ status: 200, json: { success: true } });
  });
  await page.goto("/simulator");
  await page.getByText("Manage simulated users", { exact: true }).click();
  const number = page.getByLabel("New user number", { exact: true });
  const name = page.getByLabel("Display name", { exact: true });
  await number.fill("15551230003");
  await name.fill("First user");
  await page.getByRole("button", { name: "Create user", exact: true }).click();
  await requestStarted;
  await number.fill("15551230004");
  await name.fill("Next user");
  release();
  await expect(page.getByText("User created.", { exact: true })).toBeVisible();
  await expect(number).toHaveValue("15551230004");
  await expect(name).toHaveValue("Next user");
});

test("linked media downloads first, then previews from its link", async ({
  page,
}) => {
  const link = "https://files.example/aloe.png";
  const pending: Message = {
    id: "wamid.link.1",
    phone_number_id: "1000000000000201",
    wa_id: "15551230001",
    direction: "outbound",
    body: "Aloe",
    media: {
      id: "",
      kind: "image",
      filename: "aloe.png",
      mime_type: "",
      sha256: "",
      file_size: 0,
      link,
    },
    status: "accepted",
    timestamp: "1700000000",
    error: null,
    callback_data: null,
    reply_to: null,
  };
  await useSnapshot(page, {
    ...snapshot,
    data: { ...snapshot.data, messages: [pending] },
  });
  // The image loads straight from its link; no Palomar media request is made.
  let palomarMedia = 0;
  await page.route("**/v26.0/**", async (route) => {
    palomarMedia++;
    await route.fallback();
  });
  await page.route(link, (route) =>
    route.fulfill({
      contentType: "image/png",
      body: Buffer.from(
        "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNkYAAAAAYAAjCB0C8AAAAASUVORK5CYII=",
        "base64",
      ),
    }),
  );
  await page.goto("/simulator/users/15551230001?phone=1000000000000201");
  // The user sees nothing until WhatsApp has the file and delivers the message.
  await expect(page.getByText("aloe.png")).toHaveCount(0);
  await page.evaluate(
    (message) => {
      window.dispatchEvent(
        new CustomEvent("palomar:fixture-event", {
          detail: JSON.stringify({
            id: 2,
            type: "message_changed",
            data: message,
          }),
        }),
      );
    },
    {
      ...pending,
      status: "delivered",
      media: {
        ...pending.media!,
        mime_type: "image/png",
        sha256: "b".repeat(64),
        file_size: 68,
      },
    },
  );
  await expect(page.getByText("image/png · 68 bytes")).toBeVisible();
  await expect(
    page.getByRole("link", { name: "files.example" }),
  ).toHaveAttribute("href", link);
  await page.getByRole("button", { name: "Preview attachment" }).click();
  await expect(page.getByRole("img", { name: "aloe.png" })).toHaveAttribute(
    "src",
    link,
  );
  expect(palomarMedia).toBe(0);
});

test("portal sends a hosted file by link", async ({ page }) => {
  await useSnapshot(page, snapshot);
  const sent: unknown[] = [];
  await page.route("**/v26.0/1000000000000201/messages", async (route) => {
    sent.push(route.request().postDataJSON());
    await route.fulfill({
      json: {
        messaging_product: "whatsapp",
        contacts: [{ input: "15551230001", wa_id: "15551230001" }],
        messages: [{ id: "wamid.link.2" }],
      },
    });
  });
  await page.goto("/portal/wabas/1000000000000101/media");
  await page.getByText("Send media from a link", { exact: true }).click();
  await page.getByLabel("Media type").selectOption("document");
  await page
    .getByLabel("Link", { exact: true })
    .fill("https://files.example/menu.pdf");
  await page.getByLabel("Link caption").fill("Our menu");
  await page.getByRole("button", { name: "Send from link" }).click();
  await expect
    .poll(() => sent)
    .toEqual([
      {
        messaging_product: "whatsapp",
        recipient_type: "individual",
        to: "15551230001",
        type: "document",
        document: {
          link: "https://files.example/menu.pdf",
          caption: "Our menu",
        },
      },
    ]);
});

test("simulator loads one attachment on demand and closes its preview", async ({
  page,
}) => {
  const attachment = {
    id: uploaded.id,
    kind: "document" as const,
    filename: uploaded.filename,
    mime_type: uploaded.mime_type,
    sha256: uploaded.sha256,
    file_size: uploaded.file_size,
  };
  const message: Message = {
    id: "wamid.media.1",
    phone_number_id: uploaded.phone_number_id,
    wa_id: "15551230001",
    direction: "outbound",
    body: "<caption>",
    media: attachment,
    status: "delivered",
    timestamp: "1700000000",
    error: null,
    callback_data: null,
    reply_to: null,
  };
  await useSnapshot(page, {
    ...snapshot,
    data: {
      ...snapshot.data,
      media: { [uploaded.id]: uploaded },
      messages: [message, { ...message, id: "wamid.media.2" }],
    },
  });
  let requests = 0;
  await page.route("**/v26.0/media.palomar.1", async (route) => {
    requests++;
    expect(route.request().headers().authorization).toBe(
      "Bearer EMULATOR_TOKEN",
    );
    await route.fulfill({
      status: 200,
      json: {
        url: "https://configured.example/_media/media.palomar.1?expires=123&signature=abc",
      },
    });
  });
  await page.route(/\/_media\/media\.palomar\.1\?/, async (route) => {
    requests++;
    expect(new URL(route.request().url()).origin).toBe("http://palomar.test");
    expect(route.request().headers().authorization).toBe(
      "Bearer EMULATOR_TOKEN",
    );
    expect(route.request().url()).not.toContain("EMULATOR_TOKEN");
    await route.fulfill({
      status: 200,
      contentType: "text/plain",
      body: "file bytes",
    });
  });
  await page.goto("/simulator");
  await expect(
    page.getByRole("button", { name: "Load document download", exact: true }),
  ).toHaveCount(2);
  expect(requests).toBe(0);
  await page
    .getByRole("button", { name: "Load document download", exact: true })
    .first()
    .click();
  const download = page.getByRole("link", {
    name: "Download sample.txt",
    exact: true,
  });
  await expect(download).toBeVisible();
  expect(requests).toBe(2);
  const first = await download.getAttribute("href");
  expect(first).toMatch(/^blob:/);
  await page
    .getByRole("button", { name: "Load document download", exact: true })
    .click();
  await expect.poll(() => requests).toBe(4);
  await expect(download).toBeVisible();
  await expect(download).toHaveCount(1);
  await expect(download).not.toHaveAttribute("href", first!);
  // The close control sits on the preview it closes, and hands focus back.
  const close = page.getByRole("button", {
    name: "Close preview of sample.txt",
    exact: true,
  });
  await expect(close).toHaveCount(1);
  const [closeBox, previewBox] = await Promise.all([
    close.boundingBox(),
    page.locator(".media-preview").boundingBox(),
  ]);
  // Inside the preview, in its top-right corner.
  expect(closeBox!.y - previewBox!.y).toBeLessThan(8);
  expect(
    previewBox!.x + previewBox!.width - (closeBox!.x + closeBox!.width),
  ).toBeLessThan(8);
  await close.focus();
  await page.keyboard.press("Enter");
  await expect(download).toHaveCount(0);
  await expect(
    page.getByRole("button", { name: "Load document download", exact: true }),
  ).toHaveCount(2);
  await expect(
    page
      .getByRole("button", { name: "Load document download", exact: true })
      .last(),
  ).toBeFocused();
});

test("wide screens put a focused phone beside its conversation details", async ({
  page,
}) => {
  await useSnapshot(page, snapshot);
  for (const width of [1440, 1920]) {
    await page.setViewportSize({ width, height: 1000 });
    await page.goto("/simulator");
    // Two users still sit side by side, centred in the space.
    const phones = page.locator(".phones");
    await expect(page.getByRole("article")).toHaveCount(2);
    const [row, first, last] = await Promise.all([
      phones.boundingBox(),
      page.getByRole("article").first().boundingBox(),
      page.getByRole("article").last().boundingBox(),
    ]);
    const left = first!.x - row!.x;
    const right = row!.x + row!.width - (last!.x + last!.width);
    expect(Math.abs(left - right)).toBeLessThan(4);
    await page.getByRole("button", { name: /Ana/ }).first().click();
    const details = page.getByRole("complementary", {
      name: "Ana's conversations",
    });
    await expect(details).toBeVisible();
    const [phone, panel] = await Promise.all([
      page
        .getByRole("article", { name: "Ana's simulated phone" })
        .boundingBox(),
      details.boundingBox(),
    ]);
    expect(panel!.x).toBeGreaterThan(phone!.x + phone!.width);
    expect(Math.abs(panel!.y - phone!.y)).toBeLessThan(2);
  }
  await page.setViewportSize({ width: 390, height: 844 });
  await expect(
    page.getByRole("complementary", { name: "Ana's conversations" }),
  ).toBeHidden();
  expect(
    await page.evaluate(
      () => document.documentElement.scrollWidth <= innerWidth,
    ),
  ).toBe(true);
});

test("new messages wait while a message is held, then offer a jump", async ({
  page,
}) => {
  const base: Message = {
    id: "wamid.0",
    phone_number_id: "1000000000000201",
    wa_id: "15551230001",
    direction: "outbound",
    body: "Earlier message",
    status: "delivered",
    timestamp: "1700000000",
    error: null,
    callback_data: null,
    reply_to: null,
  };
  const history = Array.from({ length: 24 }, (_, index) => ({
    ...base,
    id: `wamid.${index}`,
    body: `Earlier message ${index}`,
  }));
  await useSnapshot(page, {
    ...snapshot,
    data: { ...snapshot.data, messages: history },
  });
  let eventId = 2;
  async function arrive(body: string) {
    await page.evaluate(
      (event) =>
        window.dispatchEvent(
          new CustomEvent("palomar:fixture-event", {
            detail: JSON.stringify(event),
          }),
        ),
      {
        id: eventId,
        type: "message_changed",
        data: { ...base, id: `wamid.new.${eventId++}`, body },
      },
    );
  }
  await page.goto("/simulator");
  const phone = page.getByRole("article", { name: "Ana's simulated phone" });
  const chat = phone.getByRole("log", { name: "Ana's conversation" });
  const atBottom = () =>
    chat.evaluate(
      (body) => body.scrollHeight - body.scrollTop - body.clientHeight < 4,
    );
  await expect.poll(atBottom).toBe(true);
  // At the bottom with nothing held, arrivals follow.
  await arrive("Follows");
  await expect(phone.getByText("Follows", { exact: true })).toBeVisible();
  await expect.poll(atBottom).toBe(true);
  // Open a message's menu: an arrival must not move it.
  // Located by text: positional locators would follow new arrivals.
  const held = chat.locator(".message-bubble", {
    has: page.getByText("Earlier message 23", { exact: true }),
  });
  await held.hover();
  await held.locator(".message-actions > summary").click();
  const menu = held.locator(".message-actions > summary");
  const before = await menu.boundingBox();
  await arrive("Waits");
  const jump = phone.getByRole("button", { name: "New messages", exact: true });
  await expect(jump).toBeVisible();
  expect((await menu.boundingBox())!.y).toBe(before!.y);
  await expect(held.locator(".message-actions")).toHaveAttribute("open", "");
  // Hovering alone also holds the chat still.
  await held.locator(".message-actions > summary").click();
  await held.hover();
  const hovered = await held.boundingBox();
  await arrive("Still waits");
  await expect(chat.getByText("Still waits", { exact: true })).toHaveCount(1);
  expect((await held.boundingBox())!.y).toBe(hovered!.y);
  // The jump catches up and leaves focus in the chat.
  await jump.focus();
  await page.keyboard.press("Enter");
  await expect.poll(atBottom).toBe(true);
  await expect(jump).toHaveCount(0);
  await expect(
    phone.getByLabel("Message from Ana", { exact: true }),
  ).toBeFocused();
  // Scrolled up to read history, arrivals wait too.
  await page.mouse.move(0, 0);
  await chat.evaluate((body) => {
    body.scrollTop = 0;
    body.dispatchEvent(new Event("scroll"));
  });
  await arrive("While reading");
  await expect(jump).toBeVisible();
  expect(await chat.evaluate((body) => body.scrollTop)).toBe(0);
});

test("typing follows its conversation and clears on live updates and reset", async ({
  page,
}) => {
  const phone = "1000000000000201";
  const second = "2000000000000201";
  const user = "15551230001";
  const state: Snapshot = structuredClone(snapshot);
  state.data.phone_numbers[second] = {
    ...state.data.phone_numbers[phone]!,
    id: second,
    verified_name: "Second business",
    display_phone_number: "+1 555-010-0002",
  };
  state.data.phone_settings[second] = structuredClone(
    state.data.phone_settings[phone]!,
  );
  state.data.typing = [{ phone_number_id: phone, wa_id: user }];
  await useSnapshot(page, state);
  await page.goto("/simulator");
  const ana = page.getByRole("article", { name: "Ana's simulated phone" });
  const indicator = ana.locator(".typing-indicator");
  const status = ana.getByRole("status").filter({
    hasText: "Emulator Business is typing",
  });
  await expect(indicator).toHaveCount(1);
  await expect(status).toHaveCount(1);
  await page.screenshot({
    path: "../local/typing-indicator-preview.png",
    fullPage: true,
  });
  await page.setViewportSize({ width: 375, height: 900 });
  await expect(indicator).toBeVisible();
  await page.screenshot({
    path: "../local/typing-indicator-mobile-preview.png",
    fullPage: true,
  });
  const choice = page.getByRole("combobox", {
    name: "Business number for Ana",
    exact: true,
  });
  await choice.selectOption(second);
  await expect(indicator).toHaveCount(0);
  await expect(status).toHaveCount(0);
  await choice.selectOption(phone);
  await expect(indicator).toHaveCount(1);
  await page.evaluate(
    ({ phone, user }) => {
      window.dispatchEvent(
        new CustomEvent("palomar:fixture-event", {
          detail: JSON.stringify({
            id: 2,
            type: "typing_changed",
            data: { phone_number_id: phone, wa_id: user, active: false },
          }),
        }),
      );
    },
    { phone, user },
  );
  await expect(indicator).toHaveCount(0);
  await page.evaluate(
    ({ phone, user }) => {
      window.dispatchEvent(
        new CustomEvent("palomar:fixture-event", {
          detail: JSON.stringify({
            id: 3,
            type: "typing_changed",
            data: { phone_number_id: phone, wa_id: user, active: true },
          }),
        }),
      );
    },
    { phone, user },
  );
  await expect(indicator).toHaveCount(1);
  await page.evaluate((state) => {
    window.dispatchEvent(
      new CustomEvent("palomar:fixture-event", {
        detail: JSON.stringify({ id: 4, type: "state_reset", data: state }),
      }),
    );
  }, snapshot);
  await expect(indicator).toHaveCount(0);
});

test("creates a simulated user with normalized server fields", async ({
  page,
}) => {
  await useSnapshot(page, snapshot);
  await page.route("**/_palomar/sessions", async (route) => {
    expect(route.request().method()).toBe("POST");
    expect(route.request().postDataJSON()).toEqual({
      wa_id: "+15551230003",
      name: "Carla",
    });
    await route.fulfill({
      status: 200,
      json: { data: { wa_id: "15551230003", name: "Carla", online: true } },
    });
  });
  await page.goto("/simulator");
  await page.locator(".simulator-settings > summary").click();
  await page.getByLabel("New user number").fill("+15551230003");
  await page.getByLabel("Display name", { exact: true }).fill("Carla");
  await page.getByRole("button", { name: "Create user", exact: true }).click();
  await expect(
    page.getByRole("status").filter({ hasText: "User created." }),
  ).toBeVisible();
});

test("runtime settings opt into automatic reads with a bounded delay", async ({
  page,
}) => {
  await useSnapshot(page, snapshot);
  let patch: unknown;
  await page.route("**/_palomar/settings", async (route) => {
    patch = route.request().postDataJSON();
    await route.fulfill({
      status: 200,
      json: {
        data: {
          ...snapshot.settings,
          auto_read: true,
          auto_read_delay_ms: 1500,
        },
      },
    });
  });
  await page.goto("/portal/settings");
  const automatic = page.getByRole("checkbox", {
    name: "Read delivered messages automatically while users are online",
    exact: true,
  });
  await expect(automatic).not.toBeChecked();
  await automatic.check();
  const delay = page.getByLabel("Delivered → automatic read delay (ms)", {
    exact: true,
  });
  await expect(delay).toHaveAttribute("min", "0");
  await expect(delay).toHaveAttribute("max", "60000");
  await delay.fill("1500");
  await page
    .getByRole("button", { name: "Save runtime settings", exact: true })
    .click();
  await expect(
    page.getByText("Settings saved.", { exact: true }),
  ).toBeVisible();
  expect(patch).toEqual({ auto_read: true, auto_read_delay_ms: 1500 });
});

test("updates runtime settings and adds a scoped failure rule", async ({
  page,
}) => {
  await useSnapshot(page, snapshot);
  await page.route("**/_palomar/settings", async (route) => {
    expect(route.request().method()).toBe("PUT");
    expect(route.request().postDataJSON()).toEqual({ enforce_window: true });
    await route.fulfill({
      status: 200,
      json: { data: { ...snapshot.settings, enforce_window: true } },
    });
  });
  await page.route("**/_palomar/faults", async (route) => {
    expect(route.request().postDataJSON()).toEqual({
      recipient: "15551230001",
      waba_id: "1000000000000101",
      message_type: "text",
      mode: "async",
      code: 131026,
      count: 1,
    });
    await route.fulfill({ status: 200, json: { data: {} } });
  });
  await page.goto("/portal/settings");
  await page.getByLabel("Enforce 24-hour service window").check();
  await page.getByRole("button", { name: "Save runtime settings" }).click();
  await expect(
    page.getByText("Settings saved.", { exact: true }),
  ).toBeVisible();
  await page.getByRole("link", { name: "Faults", exact: true }).click();
  const fault = page.locator("section").filter({
    has: page.getByRole("heading", { name: "Fault rules", exact: true }),
  });
  await fault
    .getByLabel("Recipient (optional)", { exact: true })
    .fill("15551230001");
  await fault.getByRole("button", { name: "Add fault rule" }).click();
});

test("form errors appear under their fields instead of browser bubbles", async ({
  page,
}) => {
  await useSnapshot(page, snapshot);
  let posts = 0;
  await page.route("**/_palomar/faults", async (route) => {
    posts++;
    await route.fulfill({ status: 200, json: { data: {} } });
  });
  await page.goto("/portal/wabas/1000000000000101/faults");
  const form = page.locator("form").filter({
    has: page.getByRole("button", { name: "Add fault rule" }),
  });
  await expect(form).toHaveAttribute("novalidate", "");
  // Role names follow the accessibility tree, where the error is not part of the name.
  const code = form.getByRole("spinbutton", {
    name: "Error code",
    exact: true,
  });
  const count = form.getByRole("spinbutton", {
    name: "Matching sends",
    exact: true,
  });
  await code.fill("");
  await form.getByRole("button", { name: "Add fault rule" }).click();
  expect(posts).toBe(0);
  await expect(code).toBeFocused();
  await expect(code).toHaveAttribute("aria-invalid", "true");
  await expect(code).toHaveAccessibleDescription(/Fill in this field\./);
  // The field's name stays its label; the error is its description.
  await expect(count).toHaveAccessibleName("Matching sends");
  // Blur after an edit checks the field; fixing it clears the error.
  await count.fill("5000");
  await count.blur();
  await expect(count).toHaveAttribute("aria-invalid", "true");
  await expect(count).toHaveAccessibleName("Matching sends");
  await expect(count).toHaveAccessibleDescription(
    "Use a value from 1 to 1000.",
  );
  await expect(
    form.getByText("Use a value from 1 to 1000.", { exact: true }),
  ).toBeVisible();
  // The message sits under its own input, not in a grid cell of its own.
  const [input, note] = await Promise.all([
    count.boundingBox(),
    form
      .getByText("Use a value from 1 to 1000.", { exact: true })
      .boundingBox(),
  ]);
  expect(note!.y).toBeGreaterThan(input!.y + input!.height - 1);
  expect(Math.abs(note!.x - input!.x)).toBeLessThan(2);
  await count.fill("2");
  await expect(count).not.toHaveAttribute("aria-invalid");
  await code.fill("131026");
  await expect(code).not.toHaveAttribute("aria-invalid");
  await expect(form.locator(".field-error")).toHaveCount(0);
  await form.getByRole("button", { name: "Add fault rule" }).click();
  await expect.poll(() => posts).toBe(1);
});

test("/ and Ctrl/Cmd+K jump to the WABA switcher unless typing", async ({
  page,
}) => {
  await useSnapshot(page, snapshot);
  await page.goto("/portal/wabas/1000000000000101/api-log");
  const switcher = page.locator("#active-waba");
  await expect(switcher).toHaveAttribute("aria-keyshortcuts", /Control\+K/);
  await expect(page.locator(".shortcut-hint kbd")).toHaveText("/");
  await page.keyboard.press("/");
  await expect(switcher).toBeFocused();
  // Typing a slash into a field types it.
  const filter = page.getByLabel("Filter requests", { exact: true });
  await filter.fill("");
  await filter.press("/");
  await expect(filter).toHaveValue("/");
  await expect(filter).toBeFocused();
  await filter.press("Control+k");
  await expect(filter).toBeFocused();
  await page.locator("main").click({ position: { x: 4, y: 4 } });
  await page.keyboard.press("Control+k");
  await expect(switcher).toBeFocused();
  await page.locator("main").click({ position: { x: 4, y: 4 } });
  await page.keyboard.press("Meta+k");
  await expect(switcher).toBeFocused();
  // Many WABAs: the shortcut opens Find and its search box.
  const many = scaledSnapshot(10);
  await useSnapshot(page, many);
  await page.goto("/portal/wabas/1000000000000101/overview");
  await page.keyboard.press("/");
  await expect(page.getByLabel("Search WABAs", { exact: true })).toBeFocused();
  // Hundreds: the searchable switcher itself takes focus and opens.
  await useSnapshot(page, scaledSnapshot(60));
  await page.goto("/portal/wabas/1000000000000101/overview");
  await page.keyboard.press("Control+k");
  await expect(switcher).toBeFocused();
  await expect(switcher).toHaveAttribute("aria-expanded", "true");
  // The simulator has no WABA switcher, so the key stays a key.
  await page.goto("/simulator");
  await page.keyboard.press("/");
  await expect(page.locator("#active-waba")).toHaveCount(0);
});

test("sends a location from a simulated user", async ({ page }) => {
  await useSnapshot(page, snapshot);
  await page.route(
    "**/_palomar/sessions/15551230001/messages",
    async (route) => {
      expect(route.request().postDataJSON()).toEqual({
        type: "location",
        location: { latitude: 19.4326, longitude: -99.1332, name: "Centro" },
        phone_number_id: "1000000000000201",
      });
      await route.fulfill({ status: 200, json: { data: {} } });
    },
  );
  await page.goto("/simulator");
  const phone = page.getByRole("article", { name: "Ana's simulated phone" });
  await phone.getByText("Send a location or contact", { exact: true }).click();
  await phone.getByLabel("Latitude", { exact: true }).fill("19.4326");
  await phone.getByLabel("Longitude", { exact: true }).fill("-99.1332");
  await phone
    .getByLabel("Location name (optional)", { exact: true })
    .fill("Centro");
  await phone
    .getByRole("button", { name: "Send location", exact: true })
    .click();
});

test("a list message opens WhatsApp's picker and sends the chosen row", async ({
  page,
}) => {
  const state: Snapshot = {
    ...snapshot,
    data: {
      ...snapshot.data,
      messages: [
        {
          id: "wamid.list",
          phone_number_id: "1000000000000201",
          wa_id: "15551230001",
          direction: "outbound",
          body: "Pick a flow",
          status: "delivered",
          timestamp: "1700000000",
          error: null,
          callback_data: null,
          reply_to: null,
          rich: {
            type: "interactive",
            data: {
              type: "list",
              body: { text: "Pick a flow" },
              action: {
                button: "Options",
                sections: [
                  {
                    title: "Flows",
                    rows: [
                      { id: "survey", title: "Survey", description: "Static" },
                      { id: "booking", title: "Booking" },
                    ],
                  },
                ],
              },
            },
          },
        },
      ],
    },
  };
  await useSnapshot(page, state);
  let sent: unknown;
  await page.route(
    "**/_palomar/sessions/15551230001/messages",
    async (route) => {
      sent = route.request().postDataJSON();
      await route.fulfill({ status: 200, json: { data: {} } });
    },
  );
  await page.goto("/simulator");
  const phone = page.getByRole("article", { name: "Ana's simulated phone" });
  await phone.getByRole("button", { name: "Options", exact: true }).click();
  const dialog = page.getByRole("dialog", { name: "Options" });
  // Nothing is sent until a row is picked and the send button pressed.
  await expect(dialog.getByRole("button", { name: /^Send/ })).toHaveCount(0);
  await dialog.getByRole("radio", { name: /Survey/ }).check();
  await dialog
    .getByRole("button", { name: "Send Survey", exact: true })
    .click();
  await expect(dialog).toHaveCount(0);
  expect(sent).toEqual({
    type: "interactive",
    context: { message_id: "wamid.list" },
    phone_number_id: "1000000000000201",
    interactive: {
      type: "list_reply",
      list_reply: { id: "survey", title: "Survey", description: "Static" },
    },
  });
  // Escape closes the picker without sending.
  sent = undefined;
  await phone.getByRole("button", { name: "Options", exact: true }).click();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog", { name: "Options" })).toHaveCount(0);
  expect(sent).toBeUndefined();
});

test("selects a delivered interactive button and emits reply context", async ({
  page,
}) => {
  const state: Snapshot = {
    ...snapshot,
    data: {
      ...snapshot.data,
      messages: [
        {
          id: "wamid.interactive",
          phone_number_id: "1000000000000201",
          wa_id: "15551230001",
          direction: "outbound",
          body: "Choose a language",
          status: "delivered",
          timestamp: "1700000000",
          error: null,
          callback_data: null,
          reply_to: null,
          rich: {
            type: "interactive",
            data: {
              type: "button",
              body: { text: "Choose a language" },
              action: {
                buttons: [
                  { type: "reply", reply: { id: "es", title: "Español" } },
                ],
              },
            },
          },
        },
      ],
    },
  };
  await useSnapshot(page, state);
  await page.route(
    "**/_palomar/sessions/15551230001/messages",
    async (route) => {
      expect(route.request().postDataJSON()).toEqual({
        type: "interactive",
        context: { message_id: "wamid.interactive" },
        phone_number_id: "1000000000000201",
        interactive: {
          type: "button_reply",
          button_reply: { id: "es", title: "Español" },
        },
      });
      await route.fulfill({ status: 200, json: { data: {} } });
    },
  );
  await page.goto("/simulator");
  await page
    .getByRole("article", { name: "Ana's simulated phone" })
    .getByRole("button", { name: "Español", exact: true })
    .click();
});

test("answers a location request with a location quoting the request", async ({
  page,
}) => {
  const state: Snapshot = {
    ...snapshot,
    data: {
      ...snapshot.data,
      messages: [
        {
          id: "wamid.request",
          phone_number_id: "1000000000000201",
          wa_id: "15551230001",
          direction: "outbound",
          body: "Share your pickup location.",
          status: "delivered",
          timestamp: "1700000000",
          error: null,
          callback_data: null,
          reply_to: null,
          rich: {
            type: "interactive",
            data: {
              type: "location_request_message",
              body: { text: "Share your pickup location." },
              action: { name: "send_location" },
            },
          },
        },
      ],
    },
  };
  await useSnapshot(page, state);
  let shared = false;
  await page.route(
    "**/_palomar/sessions/15551230001/messages",
    async (route) => {
      expect(route.request().postDataJSON()).toEqual({
        type: "location",
        context: { message_id: "wamid.request" },
        phone_number_id: "1000000000000201",
        location: {
          latitude: 40.78291,
          longitude: -73.959075,
          name: "Guggenheim",
        },
      });
      shared = true;
      await route.fulfill({ status: 200, json: { data: {} } });
    },
  );
  await page.goto("/simulator");
  const phone = page.getByRole("article", { name: "Ana's simulated phone" });
  // WhatsApp shows a Send location row; the picker opens on tap.
  await phone
    .getByRole("button", { name: "Send location", exact: true })
    .click();
  const picker = page.getByRole("dialog", { name: "Send location" });
  await picker.getByLabel("Your latitude", { exact: true }).fill("40.78291");
  await picker.getByLabel("Your longitude", { exact: true }).fill("-73.959075");
  await expect(
    picker.getByRole("button", { name: /^Send your current location/ }),
  ).toContainText("40.78291, -73.959075");
  await picker
    .getByLabel("Your place name", { exact: true })
    .fill("Guggenheim");
  await picker.getByRole("button", { name: "Send this place" }).click();
  await expect.poll(() => shared).toBe(true);
  await expect(picker).toBeHidden();
});

test("shares the user's number from a contact request and shows a carousel", async ({
  page,
}) => {
  const base: Message = {
    id: "wamid.contact",
    phone_number_id: "1000000000000201",
    wa_id: "15551230001",
    direction: "outbound",
    body: "Share your contact",
    status: "delivered",
    timestamp: "1700000000",
    error: null,
    callback_data: null,
    reply_to: null,
  };
  const request: Message = {
    ...base,
    rich: {
      type: "interactive",
      data: {
        type: "request_contact_info",
        body: { text: "Share your contact" },
        action: { name: "request_contact_info" },
      },
    },
  };
  const carousel: Message = {
    ...base,
    id: "wamid.carousel",
    body: "New arrivals",
    timestamp: "1700000001",
    rich: {
      type: "interactive",
      data: {
        type: "carousel",
        body: { text: "New arrivals" },
        action: {
          cards: [0, 1].map((index) => ({
            card_index: index,
            type: "cta_url" as const,
            header: {
              type: "image" as const,
              image: { link: `https://shop.test/${index}.jpeg` },
            },
            body: { text: `Plant ${index + 1}` },
            action: {
              name: "cta_url" as const,
              parameters: {
                display_text: "Buy now",
                url: `https://shop.test/${index}`,
              },
            },
          })),
        },
      },
    },
  };
  await useSnapshot(page, {
    ...snapshot,
    data: { ...snapshot.data, messages: [request, carousel] },
  });
  let shared = false;
  await page.route(
    "**/_palomar/sessions/15551230001/messages",
    async (route) => {
      expect(route.request().postDataJSON()).toEqual({
        type: "share_contact_info",
        context: { message_id: "wamid.contact" },
        phone_number_id: "1000000000000201",
      });
      shared = true;
      await route.fulfill({ status: 200, json: { data: {} } });
    },
  );
  await page.goto("/simulator");
  const phone = page.getByRole("article", { name: "Ana's simulated phone" });
  // Carousel cards hang under the bubble, one per card, in a sideways row.
  const cards = phone.getByRole("list", { name: "Carousel cards" });
  await expect(cards.getByRole("listitem")).toHaveCount(2);
  await expect(cards.getByRole("listitem").first()).toContainText("Plant 1");
  // The button opens WhatsApp's choice of details; closing it sends nothing.
  const askButton = phone.getByRole("button", {
    name: "Send contact info",
    exact: true,
  });
  await askButton.click();
  const sheet = page.getByRole("dialog", { name: "Send contact info" });
  await expect(sheet).toContainText("+15551230001");
  await sheet.getByRole("button", { name: "Close Send contact info" }).click();
  await expect(sheet).toBeHidden();
  expect(shared).toBe(false);
  await askButton.click();
  await sheet
    .getByRole("button", { name: "Send contact info", exact: true })
    .click();
  await expect.poll(() => shared).toBe(true);
});

test("a carousel card's quick reply is sent as WhatsApp's button reply", async ({
  page,
}) => {
  const carousel: Message = {
    id: "wamid.carousel",
    phone_number_id: "1000000000000201",
    wa_id: "15551230001",
    direction: "outbound",
    body: "Today's drinks",
    status: "delivered",
    timestamp: "1700000000",
    error: null,
    callback_data: null,
    reply_to: null,
    rich: {
      type: "interactive",
      data: {
        type: "carousel",
        body: { text: "Today's drinks" },
        action: {
          cards: ["Espresso", "Latte"].map((name, index) => ({
            card_index: index,
            type: "cta_url" as const,
            header: {
              type: "image" as const,
              image: { link: `https://shop.test/${index}.png` },
            },
            body: { text: `*${name}*` },
            action: {
              buttons: [
                {
                  type: "quick_reply" as const,
                  quick_reply: {
                    id: `${name.toLowerCase()}-add`,
                    title: "Add to order",
                  },
                },
              ],
            },
          })),
        },
      },
    },
  };
  await useSnapshot(page, {
    ...snapshot,
    data: { ...snapshot.data, messages: [carousel] },
  });
  let sent: unknown = null;
  await page.route(
    "**/_palomar/sessions/15551230001/messages",
    async (route) => {
      sent = route.request().postDataJSON();
      await route.fulfill({ status: 200, json: { data: {} } });
    },
  );
  await page.goto("/simulator");
  const phone = page.getByRole("article", { name: "Ana's simulated phone" });
  const latte = phone
    .getByRole("list", { name: "Carousel cards" })
    .getByRole("listitem")
    .filter({ hasText: "Latte" });
  await latte.getByRole("button", { name: "Add to order" }).click();
  await expect
    .poll(() => sent)
    .toEqual({
      type: "button",
      context: { message_id: "wamid.carousel" },
      button: { payload: "latte-add", text: "Add to order" },
      phone_number_id: "1000000000000201",
    });
});

test("reply buttons hang under the bubble as WhatsApp's pills", async ({
  page,
}) => {
  await useSnapshot(page, {
    ...snapshot,
    data: {
      ...snapshot.data,
      messages: [
        {
          id: "wamid.buttons",
          phone_number_id: "1000000000000201",
          wa_id: "15551230001",
          direction: "outbound",
          body: "Ready?",
          status: "delivered",
          timestamp: "1700000000",
          error: null,
          callback_data: null,
          reply_to: null,
          rich: {
            type: "interactive",
            data: {
              type: "button",
              body: { text: "Ready?" },
              action: {
                buttons: [
                  { type: "reply", reply: { id: "yes", title: "Yes" } },
                ],
              },
            },
          },
        },
      ],
    },
  });
  await page.goto("/simulator");
  const phone = page.getByRole("article", { name: "Ana's simulated phone" });
  const yes = phone.getByRole("button", { name: "Yes", exact: true });
  await expect(yes).toBeVisible();
  // The pill is outside the bubble, so it does not count toward the bubble's text.
  await expect(phone.locator(".message-bubble")).not.toContainText("Yes");
  await expect(phone.locator(".wa-reply-buttons")).toContainText("Yes");
});

test("taps a template quick reply and reports Meta's button payload", async ({
  page,
}) => {
  const state: Snapshot = {
    ...snapshot,
    data: {
      ...snapshot.data,
      messages: [
        {
          id: "wamid.template",
          phone_number_id: "1000000000000201",
          wa_id: "15551230001",
          direction: "outbound",
          body: "Shop now.",
          status: "delivered",
          timestamp: "1700000000",
          error: null,
          callback_data: null,
          reply_to: null,
          template: {
            id: "2000000000000001",
            name: "promo",
            language: "en_US",
            category: "MARKETING",
            header: null,
            footer: null,
            buttons: [
              { type: "quick_reply", text: "Stop", payload: "stop-promos" },
              { type: "url", text: "Shop", url: "https://shop.test/" },
            ],
          },
        },
      ],
    },
  };
  await useSnapshot(page, state);
  await page.route(
    "**/_palomar/sessions/15551230001/messages",
    async (route) => {
      expect(route.request().postDataJSON()).toEqual({
        type: "button",
        context: { message_id: "wamid.template" },
        phone_number_id: "1000000000000201",
        button: { payload: "stop-promos", text: "Stop" },
      });
      await route.fulfill({ status: 200, json: { data: {} } });
    },
  );
  await page.goto("/simulator");
  const phone = page.getByRole("article", { name: "Ana's simulated phone" });
  await expect(phone.getByRole("link", { name: "Shop" })).toHaveAttribute(
    "href",
    "https://shop.test/",
  );
  await phone.getByRole("button", { name: "Stop", exact: true }).click();
});

test("quotes a delivered message in a simulator text reply", async ({
  page,
}) => {
  const message: Message = {
    id: "wamid.quoted",
    phone_number_id: "1000000000000201",
    wa_id: "15551230001",
    direction: "outbound",
    body: "Which language?",
    status: "delivered",
    timestamp: "1700000000",
    error: null,
    callback_data: null,
    reply_to: null,
  };
  await useSnapshot(page, {
    ...snapshot,
    data: { ...snapshot.data, messages: [message] },
  });
  await page.route(
    "**/_palomar/sessions/15551230001/messages",
    async (route) => {
      expect(route.request().postDataJSON()).toEqual({
        phone_number_id: "1000000000000201",
        type: "text",
        text: { body: "Español" },
        context: { message_id: message.id },
      });
      await route.fulfill({ status: 200, json: { data: {} } });
    },
  );
  await page.goto("/simulator");
  const phone = page.getByRole("article", { name: "Ana's simulated phone" });
  await phone.locator('summary[aria-label^="Message actions:"]').click();
  await phone
    .getByRole("button", {
      name: `Reply to business message: ${message.body.slice(0, 60)}`,
      exact: true,
    })
    .click();
  await expect(
    phone.getByRole("status").filter({ hasText: "Replying to" }),
  ).toContainText("Which language?");
  await phone
    .getByRole("textbox", { name: "Message from Ana", exact: true })
    .fill("Español");
  await phone.getByRole("button", { name: "Send as Ana", exact: true }).click();
  await expect(
    phone.getByRole("button", { name: "Cancel reply", exact: true }),
  ).toHaveCount(0);
});

test("a quoted reply previews the first lines of a long message", async ({
  page,
}) => {
  const menu: Message = {
    id: "wamid.menu",
    phone_number_id: "1000000000000201",
    wa_id: "15551230001",
    direction: "outbound",
    body: "Main menu\n1. Orders\n2. Billing\n3. Survey\n4. Talk to an agent",
    status: "delivered",
    timestamp: "1700000000",
    error: null,
    callback_data: null,
    reply_to: null,
  };
  const reply: Message = {
    ...menu,
    id: "wamid.reply",
    direction: "inbound",
    body: "Survey",
    timestamp: "1700000010",
    reply_to: menu.id,
  };
  await useSnapshot(page, {
    ...snapshot,
    data: { ...snapshot.data, messages: [menu, reply] },
  });
  await page.goto("/simulator");
  const phone = page.getByRole("article", { name: "Ana's simulated phone" });
  const quote = phone.locator(".reply-quote p");
  await expect(quote).toContainText("Main menu");
  const layout = await quote.evaluate((element) => {
    const style = getComputedStyle(element);
    return {
      scrollTop: element.scrollTop,
      overflowY: style.overflowY,
      height: element.getBoundingClientRect().height,
      lineHeight: Number.parseFloat(style.lineHeight),
      fontSize: Number.parseFloat(style.fontSize),
    };
  });
  // The quote starts at its first line, cannot scroll, and shows at most three lines.
  expect(layout.scrollTop).toBe(0);
  expect(layout.overflowY).toBe("hidden");
  const line = Number.isNaN(layout.lineHeight)
    ? layout.fontSize * 1.5
    : layout.lineHeight;
  expect(layout.height).toBeLessThanOrEqual(line * 3 + 1);
});

test("removes a user reaction without adding a standalone chat bubble", async ({
  page,
}) => {
  const message: Message = {
    id: "wamid.target",
    phone_number_id: "1000000000000201",
    wa_id: "15551230001",
    direction: "outbound",
    body: "Received",
    status: "delivered",
    timestamp: "1700000000",
    error: null,
    callback_data: null,
    reply_to: null,
  };
  const reaction: Message = {
    ...message,
    id: "wamid.reaction",
    body: "👍",
    direction: "inbound",
    rich: { type: "reaction", data: { message_id: message.id, emoji: "👍" } },
  };
  await useSnapshot(page, {
    ...snapshot,
    data: { ...snapshot.data, messages: [message, reaction] },
  });
  await page.route(
    "**/_palomar/sessions/15551230001/messages",
    async (route) => {
      expect(route.request().postDataJSON()).toEqual({
        phone_number_id: "1000000000000201",
        type: "reaction",
        reaction: { message_id: message.id, emoji: "" },
      });
      await route.fulfill({ status: 200, json: { data: {} } });
    },
  );
  await page.goto("/simulator");
  const phone = page.getByRole("article", { name: "Ana's simulated phone" });
  await expect(
    phone.getByLabel("User reaction 👍", { exact: true }),
  ).toBeVisible();
  await expect(phone.locator(".message-bubble")).toHaveCount(1);
  await phone.locator('summary[aria-label^="Message actions:"]').click();
  await phone
    .getByRole("group", {
      name: `Reaction for ${message.body.slice(0, 60)}`,
      exact: true,
    })
    .getByRole("button", { name: "Remove reaction 👍", exact: true })
    .click();
});

test("switches WABAs without leaking template lists and retains account drafts", async ({
  page,
}) => {
  const other = "2000000000000001";
  const template: Template = {
    id: "2000000000000010",
    waba_id: snapshot.data.waba_id,
    name: "alpha_only",
    language: "en_US",
    category: "UTILITY",
    parameter_format: "POSITIONAL",
    status: "APPROVED",
    rejected_reason: null,
    components: [{ type: "BODY", text: "Alpha body" }],
  };
  const state: Snapshot = {
    ...snapshot,
    data: {
      ...snapshot.data,
      wabas: {
        ...snapshot.data.wabas,
        [other]: {
          id: other,
          business_id: "1000000000000000",
          name: "Beta",
          catalog_id: null,
        },
      },
      templates: {
        [template.id]: template,
        "2000000000000011": {
          ...template,
          id: "2000000000000011",
          waba_id: other,
          name: "beta_only",
          components: [{ type: "BODY", text: "Beta body" }],
        },
      },
    },
  };
  await useSnapshot(page, state);
  await page.goto(`/portal/wabas/${snapshot.data.waba_id}/templates`);
  await page
    .locator("summary")
    .filter({ hasText: "Create a template" })
    .click();
  const form = page
    .locator("details")
    .filter({ has: page.locator("summary", { hasText: "Create a template" }) });
  await form.getByLabel("Template name", { exact: true }).fill("draft_alpha");
  await page.getByLabel("Active WABA", { exact: true }).selectOption(other);
  await expect(
    page.getByRole("heading", { name: /^beta_only\b/ }),
  ).toBeVisible();
  await expect(
    page.getByRole("heading", { name: /^alpha_only\b/ }),
  ).toHaveCount(0);
  await page
    .locator("summary")
    .filter({ hasText: "Create a template" })
    .click();
  await expect(form.getByLabel("Template name", { exact: true })).toHaveValue(
    "",
  );
  await page
    .getByLabel("Active WABA", { exact: true })
    .selectOption(snapshot.data.waba_id);
  await page
    .locator("summary")
    .filter({ hasText: "Create a template" })
    .click();
  await expect(form.getByLabel("Template name", { exact: true })).toHaveValue(
    "draft_alpha",
  );
  await page.goBack();
  await expect(page.getByLabel("Active WABA", { exact: true })).toHaveValue(
    other,
  );
});

test("creates a WABA from a live event and renders an empty scoped account", async ({
  page,
}) => {
  await useSnapshot(page, snapshot);
  const waba = {
    id: "2000000000000001",
    business_id: "1000000000000000",
    name: "Beta workspace",
    catalog_id: null,
  };
  await page.route("**/_palomar/wabas", async (route) => {
    expect(route.request().postDataJSON()).toEqual({
      name: waba.name,
      business_id: "1000000000000000",
    });
    await route.fulfill({ status: 200, json: { data: waba } });
    await page.evaluate(
      (waba) =>
        window.dispatchEvent(
          new CustomEvent("palomar:fixture-event", {
            detail: JSON.stringify({ id: 2, type: "waba_changed", data: waba }),
          }),
        ),
      waba,
    );
  });
  await page.goto("/portal/accounts");
  await page.getByText("Add a WABA", { exact: true }).click();
  await page.getByLabel("New WABA name", { exact: true }).fill(waba.name);
  await page.getByRole("button", { name: "Create WABA", exact: true }).click();
  await expect(page.getByText("WABA created.", { exact: true })).toBeVisible();
  await page.getByRole("link", { name: waba.name, exact: true }).last().click();
  await expect(
    page.getByRole("heading", { name: waba.name, level: 1 }),
  ).toBeVisible();
  await expect(
    page.getByRole("link", { name: "Send one from Messages" }),
  ).toBeVisible();
  await page.screenshot({
    path: "../local/multi-waba-overview.png",
    fullPage: true,
  });
});

test("an unknown WABA URL does not fall back to the default account", async ({
  page,
}) => {
  await useSnapshot(page, snapshot);
  await page.goto("/portal/wabas/2000000000000099/templates");
  await expect(
    page.getByRole("heading", { name: "Account unavailable", exact: true }),
  ).toBeVisible();
  await expect(
    page.getByRole("button", { name: "Create template", exact: true }),
  ).toHaveCount(0);
});

test("a simulated user keeps separate drafts and sends to numbers in two WABAs", async ({
  page,
}) => {
  const waba = "2000000000000001";
  const phone = "2000000000000002";
  const original = "1000000000000201";
  const state: Snapshot = {
    ...snapshot,
    data: {
      ...snapshot.data,
      wabas: {
        ...snapshot.data.wabas,
        [waba]: {
          id: waba,
          business_id: "1000000000000000",
          name: "Beta",
          catalog_id: null,
        },
      },
      phone_numbers: {
        ...snapshot.data.phone_numbers,
        [phone]: {
          id: phone,
          waba_id: waba,
          verified_name: "Beta Number",
          display_phone_number: "+15550100002",
        },
      },
      phone_settings: {
        ...snapshot.data.phone_settings,
        [phone]: snapshot.data.phone_settings[original]!,
      },
    },
  };
  await useSnapshot(page, state);
  const sent: string[] = [];
  await page.route(
    "**/_palomar/sessions/15551230001/messages",
    async (route) => {
      sent.push(route.request().postDataJSON().phone_number_id);
      await route.fulfill({ status: 200, json: { data: {} } });
    },
  );
  await page.goto("/simulator");
  const composer = page.getByLabel("Message from Ana", { exact: true });
  const select = page.getByLabel("Business number for Ana", { exact: true });
  await composer.fill("Draft for original");
  await select.selectOption(phone);
  await expect(composer).toHaveValue("");
  await composer.fill("Draft for beta");
  await select.selectOption(original);
  await expect(composer).toHaveValue("Draft for original");
  await page.getByRole("button", { name: "Send as Ana", exact: true }).click();
  await expect(composer).toHaveValue("");
  await select.selectOption(phone);
  await expect(composer).toHaveValue("Draft for beta");
  await page.getByRole("button", { name: "Send as Ana", exact: true }).click();
  await expect(composer).toHaveValue("");
  expect(sent).toEqual([original, phone]);
  await select.focus();
  await page.keyboard.press("Tab");
  await expect(
    page.getByRole("button", { name: "Open chats for Ana", exact: true }),
  ).toBeFocused();
  await page.keyboard.press("Tab");
  await expect(composer).toBeFocused();
  await page.setViewportSize({ width: 390, height: 844 });
  expect(
    await page.evaluate(
      () => document.documentElement.scrollWidth <= window.innerWidth,
    ),
  ).toBe(true);
});

test("creates a business and provisions a WABA with that explicit owner", async ({
  page,
}) => {
  await useSnapshot(page, snapshot);
  const business = { id: "2000000000000100", name: "Second business" };
  const waba = {
    id: "2000000000000101",
    business_id: business.id,
    name: "Second WABA",
    catalog_id: null,
  };
  await page.route("**/_palomar/businesses", async (route) => {
    expect(route.request().postDataJSON()).toEqual({ name: business.name });
    await route.fulfill({ status: 200, json: { data: business } });
    await page.evaluate(
      (business) =>
        window.dispatchEvent(
          new CustomEvent("palomar:fixture-event", {
            detail: JSON.stringify({
              id: 2,
              type: "business_changed",
              data: business,
            }),
          }),
        ),
      business,
    );
  });
  await page.route("**/_palomar/wabas", async (route) => {
    expect(route.request().postDataJSON()).toEqual({
      name: waba.name,
      business_id: business.id,
    });
    await route.fulfill({ status: 200, json: { data: waba } });
    await page.evaluate(
      (waba) =>
        window.dispatchEvent(
          new CustomEvent("palomar:fixture-event", {
            detail: JSON.stringify({ id: 3, type: "waba_changed", data: waba }),
          }),
        ),
      waba,
    );
  });
  await page.goto("/portal/accounts");
  await page.getByText("Add a business", { exact: true }).click();
  await page.getByText("Add a WABA", { exact: true }).click();
  await page
    .getByLabel("New business name", { exact: true })
    .fill(business.name);
  await page
    .getByRole("button", { name: "Create business", exact: true })
    .click();
  await expect(
    page.getByText("Business created.", { exact: true }),
  ).toBeVisible();
  await page
    .getByRole("combobox", { name: "Owning business", exact: true })
    .selectOption(business.id);
  await page.getByLabel("New WABA name", { exact: true }).fill(waba.name);
  await page.getByRole("button", { name: "Create WABA", exact: true }).click();
  await expect(page.getByText("WABA created.", { exact: true })).toBeVisible();
  await page.getByRole("link", { name: waba.name, exact: true }).click();
  await expect(
    page.getByRole("heading", { name: waba.name, level: 1 }),
  ).toBeVisible();
  await expect(page.locator(".account-context")).toContainText(business.name);
});

test("a deleted selected business must be replaced explicitly before WABA creation", async ({
  page,
}) => {
  const business = { id: "2000000000000100", name: "Temporary business" };
  await useSnapshot(page, {
    ...snapshot,
    data: {
      ...snapshot.data,
      businesses: { ...snapshot.data.businesses, [business.id]: business },
    },
  });
  await page.goto("/portal/accounts");
  await page.getByText("Add a WABA", { exact: true }).click();
  await page
    .getByRole("combobox", { name: "Owning business", exact: true })
    .selectOption(business.id);
  await page.evaluate(
    (id) =>
      window.dispatchEvent(
        new CustomEvent("palomar:fixture-event", {
          detail: JSON.stringify({ id: 2, type: "business_deleted", data: id }),
        }),
      ),
    business.id,
  );
  await expect(
    page.getByRole("combobox", { name: "Owning business", exact: true }),
  ).toHaveValue("");
  await expect(
    page.getByRole("button", { name: "Create WABA", exact: true }),
  ).toBeDisabled();
  await page
    .getByRole("combobox", { name: "Owning business", exact: true })
    .selectOption("1000000000000000");
  await expect(
    page.getByRole("button", { name: "Create WABA", exact: true }),
  ).toBeEnabled();
});

test("issues a scoped credential once and revokes it from instance settings", async ({
  page,
}) => {
  await useSnapshot(page, snapshot);
  const data = {
    id: "2000000000000900",
    name: "SDK client",
    waba_id: snapshot.data.waba_id,
    access: "read_only",
  };
  const token = "palomar_scoped_" + "a".repeat(64);
  let active = false;
  await page.route("**/_palomar/credentials", async (route) => {
    if (route.request().method() === "POST") {
      expect(route.request().postDataJSON()).toEqual({
        name: data.name,
        waba_id: data.waba_id,
        access: "read_only",
      });
      active = true;
      await route.fulfill({ status: 200, json: { data, access_token: token } });
    } else
      await route.fulfill({
        status: 200,
        json: { data: active ? [data] : [] },
      });
  });
  await page.route(`**/_palomar/credentials/${data.id}`, async (route) => {
    expect(route.request().method()).toBe("DELETE");
    active = false;
    await route.fulfill({ status: 200, json: { success: true } });
  });
  await page.goto("/portal/settings");
  await page.getByLabel("Credential name", { exact: true }).fill(data.name);
  await page
    .getByRole("combobox", { name: "Credential WABA", exact: true })
    .selectOption(data.waba_id);
  await page
    .getByRole("button", { name: "Issue scoped token", exact: true })
    .click();
  await expect(
    page.getByLabel("New scoped token", { exact: true }),
  ).toHaveValue(token);
  await page
    .getByRole("button", { name: "Dismiss token", exact: true })
    .click();
  await page
    .getByRole("button", { name: "Refresh credentials", exact: true })
    .click();
  await expect(
    page.getByLabel("New scoped token", { exact: true }),
  ).toHaveCount(0);
  await page
    .getByRole("button", { name: `Revoke ${data.name}`, exact: true })
    .click();
  await page
    .getByRole("button", { name: "Keep credential", exact: true })
    .click();
  await expect(
    page.getByRole("button", { name: `Revoke ${data.name}`, exact: true }),
  ).toBeFocused();
  expect(active).toBe(true);
  await page
    .getByRole("button", { name: `Revoke ${data.name}`, exact: true })
    .click();
  await page.keyboard.press("Escape");
  await expect(
    page.getByRole("button", { name: `Revoke ${data.name}`, exact: true }),
  ).toBeFocused();
  expect(active).toBe(true);
  await page
    .getByRole("button", { name: `Revoke ${data.name}`, exact: true })
    .click();
  // The dialog renders inside a nowrap table cell; its text must still wrap.
  const description = page.locator("dialog.workspace-dialog p").first();
  expect(
    await description.evaluate((node) => node.scrollWidth <= node.clientWidth),
  ).toBe(true);
  await page
    .getByRole("button", { name: "Revoke credential", exact: true })
    .click();
  await expect(
    page.getByText("Credential revoked.", { exact: true }),
  ).toBeVisible();
  await expect(
    page.getByRole("button", { name: `Revoke ${data.name}`, exact: true }),
  ).toHaveCount(0);
});

test("portal sections form a persistent left sidebar on desktop", async ({
  page,
}) => {
  await page.goto("/portal");
  const nav = page.getByRole("navigation", { name: "Portal sections" });
  await expect(nav).toBeVisible();
  await expect(
    page.getByRole("button", { name: "Menu", exact: true }),
  ).toBeHidden();
  const bounds = await nav.boundingBox();
  const content = await page.getByRole("main").boundingBox();
  expect(bounds).not.toBeNull();
  expect(content).not.toBeNull();
  expect(bounds!.x + bounds!.width).toBeLessThanOrEqual(content!.x);
  await nav.getByRole("link", { name: "Templates", exact: true }).click();
  await expect(
    nav.getByRole("link", { name: "Templates", exact: true }),
  ).toHaveAttribute("aria-current", "page");
  await expect(page.getByLabel("Active WABA", { exact: true })).toHaveValue(
    snapshot.data.waba_id,
  );
  await page.screenshot({
    path: "../local/sidebar-preview.png",
    fullPage: true,
  });
});

test("mobile navigation expands, supports Escape, and closes after selecting a page", async ({
  page,
}) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto("/portal");
  const menu = page.getByRole("button", { name: "Menu", exact: true });
  const nav = page.getByRole("navigation", { name: "Portal sections" });
  await expect(menu).toHaveAttribute("aria-expanded", "false");
  await expect(nav).toBeHidden();
  await menu.click();
  await expect(menu).toHaveAttribute("aria-expanded", "true");
  await expect(nav).toBeVisible();
  await page.screenshot({
    path: "../local/sidebar-mobile-preview.png",
    fullPage: true,
  });
  await nav.getByRole("link", { name: "Overview", exact: true }).focus();
  await page.keyboard.press("Escape");
  await expect(menu).toBeFocused();
  await expect(nav).toBeHidden();
  await menu.click();
  await nav.getByRole("link", { name: "Webhooks", exact: true }).click();
  await expect(page).toHaveURL(
    new RegExp(`/portal/wabas/${snapshot.data.waba_id}/webhooks$`),
  );
  await expect(menu).toHaveAttribute("aria-expanded", "false");
  await expect(nav).toBeHidden();
  await expect(page.getByRole("main")).toBeFocused();
  expect(
    await page.evaluate(
      () => document.documentElement.scrollWidth <= window.innerWidth,
    ),
  ).toBe(true);
});

test("WhatsApp-style chat list switches businesses without mixing user drafts", async ({
  page,
}) => {
  const id = "2000000000000002";
  const state: Snapshot = {
    ...snapshot,
    data: {
      ...snapshot.data,
      phone_numbers: {
        ...snapshot.data.phone_numbers,
        [id]: {
          id,
          waba_id: snapshot.data.waba_id,
          verified_name: "North Shop",
          display_phone_number: "+15550100002",
        },
      },
    },
  };
  await useSnapshot(page, state);
  await page.goto("/simulator");
  const phone = page.getByRole("article", { name: "Ana's simulated phone" });
  const composer = phone.getByLabel("Message from Ana", { exact: true });
  await composer.fill("Draft for original business");
  await phone
    .getByRole("button", { name: "Open chats for Ana", exact: true })
    .click();
  await expect(
    phone.getByRole("heading", { name: "Chats", exact: true }),
  ).toBeVisible();
  await phone.getByRole("button", { name: /North Shop/ }).click();
  await expect(phone.locator(".chat-header h2")).toHaveText("North Shop");
  await expect(composer).toHaveValue("");
  await phone
    .getByRole("button", { name: "Open chats for Ana", exact: true })
    .click();
  await phone
    .locator(".whatsapp-chat-row")
    .filter({ has: page.getByText("Emulator Business", { exact: true }) })
    .click();
  await expect(composer).toHaveValue("Draft for original business");
  const chooser = page.waitForEvent("filechooser");
  await phone
    .getByRole("button", { name: "Attach media as Ana", exact: true })
    .click();
  expect((await chooser).isMultiple()).toBe(false);
  await page.setViewportSize({ width: 390, height: 844 });
  expect(
    await page.evaluate(
      () => document.documentElement.scrollWidth <= window.innerWidth,
    ),
  ).toBe(true);
  await page.screenshot({
    path: "../local/whatsapp-simulator-preview.png",
    fullPage: true,
  });
});

test("text sender uses the chosen owned number and retains its credential on navigation", async ({
  page,
}) => {
  const second = {
    ...snapshot.data.phone_numbers["1000000000000201"]!,
    id: "2000000000000999",
    display_phone_number: "+15550100999",
  };
  await useSnapshot(page, {
    ...snapshot,
    data: {
      ...snapshot.data,
      phone_numbers: { ...snapshot.data.phone_numbers, [second.id]: second },
    },
  });
  let submitted = false;
  await page.route(`**/v26.0/${second.id}/messages`, async (route) => {
    expect(route.request().headers().authorization).toBe(
      "Bearer local-custom-token",
    );
    expect(route.request().postDataJSON().text.body).toBe("Selected sender");
    submitted = true;
    await route.fulfill({
      status: 200,
      json: { messages: [{ id: "wamid.selected" }] },
    });
  });
  await page.goto("/portal");
  await page.getByRole("link", { name: "Messages", exact: true }).click();
  const panel = page.locator("section").filter({
    has: page.getByRole("heading", {
      name: "Send a text message",
      exact: true,
    }),
  });
  const bar = page.locator("section.send-bar");
  // The token is shared and named; it opens for editing only on request.
  await expect(bar.getByText("Using your default access token.")).toBeVisible();
  await bar.getByRole("button", { name: "Change token" }).click();
  await bar
    .getByLabel("Access token", { exact: true })
    .fill("local-custom-token");
  await bar.getByRole("button", { name: "Done" }).click();
  await expect(
    bar.getByText("Using a different access token for this account."),
  ).toBeVisible();
  await page.getByRole("link", { name: "Overview", exact: true }).click();
  await page.getByRole("link", { name: "Messages", exact: true }).click();
  await bar.getByRole("button", { name: "Change token" }).click();
  await expect(bar.getByLabel("Access token", { exact: true })).toHaveValue(
    "local-custom-token",
  );
  await bar
    .getByRole("group", { name: "From", exact: true })
    .getByRole("radio", { name: /\+15550100999/ })
    .check();
  await panel.getByLabel("Message", { exact: true }).fill("Selected sender");
  await panel
    .getByRole("button", { name: "Send as business", exact: true })
    .click();
  await expect.poll(() => submitted).toBe(true);
});

test("composer supports Enter, Shift+Enter and composition without accidental sends", async ({
  page,
}) => {
  await useSnapshot(page, snapshot);
  let sent = 0;
  await page.route(
    "**/_palomar/sessions/15551230001/messages",
    async (route) => {
      sent += 1;
      await route.fulfill({
        status: 200,
        json: { data: { id: "wamid.keyboard" } },
      });
    },
  );
  await page.goto("/simulator");
  const input = page.getByLabel("Message from Ana", { exact: true });
  await input.fill("First line");
  await input.press("Shift+Enter");
  await expect(input).toHaveValue("First line\n");
  await input.dispatchEvent("keydown", {
    key: "Enter",
    code: "Enter",
    isComposing: true,
    bubbles: true,
  });
  expect(sent).toBe(0);
  await input.press("Enter");
  await expect.poll(() => sent).toBe(1);
  await expect(input).toHaveValue("");
});

test("user deletion names the target and cancellation makes no request", async ({
  page,
}) => {
  await useSnapshot(page, snapshot);
  let deletes = 0;
  await page.route("**/_palomar/sessions/15551230001", async (route) => {
    deletes += 1;
    await route.fulfill({ status: 200, json: { success: true } });
  });
  await page.goto("/simulator");
  await page.locator(".simulator-settings > summary").click();
  await page
    .getByRole("combobox", { name: "Existing user", exact: true })
    .selectOption("15551230001");
  await page.getByRole("button", { name: "Delete user", exact: true }).click();
  const dialog = page.getByRole("dialog");
  await expect(dialog).toContainText("Ana");
  await expect(dialog).toContainText("history");
  await dialog.getByRole("button", { name: "Keep user", exact: true }).click();
  await expect(dialog).toHaveCount(0);
  expect(deletes).toBe(0);
});

test("visible chats announce new business messages without announcing snapshot history", async ({
  page,
}) => {
  await useSnapshot(page, snapshot);
  await page.goto("/simulator");
  await page.getByRole("button", { name: /Ana.*15551230001/ }).click();
  const phone = page.getByRole("article", { name: "Ana's simulated phone" });
  const live = phone.locator('p[aria-live="polite"]');
  const historical: Message = {
    id: "wamid.history",
    waba_id: "1000000000000101",
    phone_number_id: "1000000000000201",
    wa_id: "15551230001",
    direction: "outbound",
    body: "Historical message",
    status: "delivered",
    timestamp: "1700000000",
    error: null,
    callback_data: null,
    reply_to: null,
  };
  await page.evaluate(
    ({ state, message }) =>
      window.dispatchEvent(
        new CustomEvent("palomar:fixture-event", {
          detail: JSON.stringify({
            id: 2,
            type: "snapshot",
            data: {
              state: { ...state, data: { ...state.data, messages: [message] } },
              missed_events: 0,
            },
          }),
        }),
      ),
    { state: snapshot, message: historical },
  );
  await expect(
    phone.getByText("Historical message", { exact: true }),
  ).toBeVisible();
  await expect(live).toHaveText("");
  await page.evaluate(
    (message) =>
      window.dispatchEvent(
        new CustomEvent("palomar:fixture-event", {
          detail: JSON.stringify({
            id: 3,
            type: "message_changed",
            data: { ...message, id: "wamid.live", body: "New business reply" },
          }),
        }),
      ),
    historical,
  );
  await expect(live).toContainText("New business reply");
  // Side-by-side phones keep announcing their own user's arrivals.
  await page.getByRole("button", { name: /All users/ }).click();
  await page.evaluate(
    (message) =>
      window.dispatchEvent(
        new CustomEvent("palomar:fixture-event", {
          detail: JSON.stringify({
            id: 4,
            type: "message_changed",
            data: { ...message, id: "wamid.side", body: "Side by side reply" },
          }),
        }),
      ),
    historical,
  );
  await expect(live).toContainText("Side by side reply");
});

test("settings have associated compact checkboxes and usable narrow form controls", async ({
  page,
}) => {
  await useSnapshot(page, snapshot);
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto("/portal/settings");
  const checkbox = page.getByRole("checkbox", {
    name: "Enforce 24-hour service window",
    exact: true,
  });
  await expect(checkbox).not.toBeChecked();
  await page
    .getByText("Enforce 24-hour service window", { exact: true })
    .click();
  await expect(checkbox).toBeChecked();
  const box = await checkbox.boundingBox();
  expect(box?.width).toBeLessThanOrEqual(20);
  const save = await page
    .getByRole("button", { name: "Save runtime settings", exact: true })
    .boundingBox();
  expect(save?.height).toBeGreaterThanOrEqual(32);
  expect(
    await page.evaluate(
      () => document.documentElement.scrollWidth <= window.innerWidth,
    ),
  ).toBe(true);
});

test("webhook fields save subscriptions and versions independently of callback verification", async ({
  page,
}) => {
  await useSnapshot(page, snapshot);
  let saved = false;
  await page.route("**/_palomar/webhook-fields", async (route) => {
    if (route.request().method() === "GET") {
      await route.fallback();
      return;
    }
    const body = route.request().postDataJSON();
    expect(body.fields).toContain("message_template_status_update");
    expect(body.versions.message_template_status_update).toBe("v26.0");
    saved = true;
    await route.fulfill({ status: 200, json: { success: true } });
    await page.evaluate(
      (body) =>
        window.dispatchEvent(
          new CustomEvent("palomar:fixture-event", {
            detail: JSON.stringify({
              id: 2,
              type: "subscriptions_changed",
              data: {
                ...body.base,
                fields: body.fields,
                versions: body.versions,
              },
            }),
          }),
        ),
      { ...body, base: snapshot.data.subscriptions },
    );
  });
  await page.goto("/portal/wabas/1000000000000101/webhooks");
  await page
    .getByRole("checkbox", {
      name: "Subscribe to message_template_status_update",
      exact: true,
    })
    .check();
  await page
    .getByRole("combobox", {
      name: "Version for message_template_status_update",
      exact: true,
    })
    .selectOption("v26.0");
  await page
    .getByRole("button", { name: "Save field settings", exact: true })
    .click();
  await expect.poll(() => saved).toBe(true);
  await expect(
    page.getByText("App-wide webhook field settings saved.", { exact: true }),
  ).toBeVisible();
  await expect(
    page.getByRole("button", { name: "Test account_alerts", exact: true }),
  ).toHaveCount(0);
  await page
    .getByRole("button", { name: /^Show \d+ fields not supported yet$/ })
    .click();
  await expect(
    page.getByRole("button", { name: "Test account_alerts", exact: true }),
  ).toBeDisabled();
  await page.setViewportSize({ width: 390, height: 844 });
  expect(
    await page.evaluate(
      () => document.documentElement.scrollWidth <= window.innerWidth,
    ),
  ).toBe(true);
  await page.screenshot({
    path: "../local/webhook-fields-mobile-preview.png",
    fullPage: true,
  });
});

test("webhook test previews do not send and synthetic delivery appears in the journal", async ({
  page,
}) => {
  await useSnapshot(page, snapshot);
  let sent = 0;
  await page.route("**/_palomar/webhook-tests/preview", async (route) => {
    expect(route.request().postDataJSON().waba_id).toBe("1000000000000101");
    await route.fulfill({
      status: 200,
      json: {
        body: '{"object":"whatsapp_business_account"}',
        endpoint: "http://receiver.test/callback",
        subscribed: false,
      },
    });
  });
  await page.route("**/_palomar/webhook-tests", async (route) => {
    const body = route.request().postDataJSON();
    expect(body).toMatchObject({
      field: "messages",
      version: "v26.0",
      scenario: "received",
      phone_number_id: "1000000000000201",
    });
    sent += 1;
    await route.fulfill({ status: 200, json: { data: "webhook.test.1" } });
    const hook: Webhook = {
      id: "webhook.test.1",
      waba_id: "1000000000000101",
      timestamp: "1700000000",
      status: "delivered",
      endpoint: "http://receiver.test/callback",
      attempts: [],
      total_attempts: 1,
      headers: { "X-Hub-Signature-256": `sha256=${"0".repeat(64)}` },
      body: '{"object":"whatsapp_business_account"}',
      test: {
        field: body.field,
        version: body.version,
        scenario: body.scenario,
      },
    };
    await page.evaluate(
      (hook) =>
        window.dispatchEvent(
          new CustomEvent("palomar:fixture-event", {
            detail: JSON.stringify({
              id: 2,
              type: "webhook_recorded",
              data: hook,
            }),
          }),
        ),
      hook,
    );
  });
  await page.goto("/portal/wabas/1000000000000101/webhooks");
  await page
    .getByRole("button", { name: "Test messages", exact: true })
    .click();
  const dialog = page.getByRole("dialog", {
    name: "Test messages",
    exact: true,
  });
  await expect(dialog.getByLabel("Test payload preview")).toContainText(
    "whatsapp_business_account",
  );
  expect(sent).toBe(0);
  await expect(dialog).toContainText("Natural delivery is not subscribed");
  await dialog
    .getByRole("button", { name: "Send test event", exact: true })
    .click();
  await expect.poll(() => sent).toBe(1);
  await dialog.getByRole("button", { name: "Close test", exact: true }).click();
  await expect(
    page.getByText("Synthetic test · messages · v26.0 · received", {
      exact: true,
    }),
  ).toBeVisible();
  await page.screenshot({
    path: "../local/webhook-console-preview.png",
    fullPage: true,
  });
});

test("webhook tests require a verified callback and leave subscriptions unchanged", async ({
  page,
}) => {
  await useSnapshot(page, snapshot);
  await page.route("**/_palomar/webhook-tests/preview", async (route) =>
    route.fulfill({
      status: 200,
      json: { body: "{}", endpoint: null, subscribed: false },
    }),
  );
  await page.goto("/portal/wabas/1000000000000101/webhooks");
  const subscribe = page.getByRole("checkbox", {
    name: "Subscribe to messages",
    exact: true,
  });
  const original = await subscribe.isChecked();
  await page
    .getByRole("button", { name: "Test messages", exact: true })
    .click();
  const dialog = page.getByRole("dialog");
  await expect(dialog).toContainText("No verified callback configured");
  await expect(
    dialog.getByRole("button", { name: "Send test event", exact: true }),
  ).toBeDisabled();
  await dialog.getByRole("button", { name: "Close test", exact: true }).click();
  expect(await subscribe.isChecked()).toBe(original);
});

for (const replacement of ["state_reset", "snapshot"] as const) {
  test(`text sender requires reselection after ${replacement} removes its chosen phone`, async ({
    page,
  }) => {
    const second = {
      ...snapshot.data.phone_numbers["1000000000000201"]!,
      id: "2000000000000999",
      display_phone_number: "+15550100999",
    };
    await useSnapshot(page, {
      ...snapshot,
      data: {
        ...snapshot.data,
        phone_numbers: { ...snapshot.data.phone_numbers, [second.id]: second },
      },
    });
    const sent: string[] = [];
    await page.route("**/v26.0/*/messages", async (route) => {
      sent.push(new URL(route.request().url()).pathname);
      expect(route.request().postDataJSON().text.body).toBe("Keep this draft");
      await route.fulfill({
        status: 200,
        json: { messages: [{ id: "wamid.reselected" }] },
      });
    });
    await page.goto("/portal/wabas/1000000000000101/messages");
    const panel = page.locator("section").filter({
      has: page.getByRole("heading", {
        name: "Send a text message",
        exact: true,
      }),
    });
    const picker = page.locator("section.send-bar").getByRole("group", {
      name: "From",
      exact: true,
    });
    // The textarea's text joins its label's content after typing; use the accessible name.
    const message = panel.getByRole("textbox", {
      name: "Message",
      exact: true,
    });
    await picker.getByRole("radio", { name: /15550100999/ }).check();
    await message.fill("Keep this draft");
    const send = panel.getByRole("button", {
      name: "Send as business",
      exact: true,
    });
    await expect(send).toBeEnabled();
    await page.evaluate(
      ({ replacement, state }) =>
        window.dispatchEvent(
          new CustomEvent("palomar:fixture-event", {
            detail: JSON.stringify({
              id: 2,
              type: replacement,
              data:
                replacement === "snapshot"
                  ? { state, missed_events: 1 }
                  : state,
            }),
          }),
        ),
      { replacement, state: snapshot },
    );
    await expect(picker.getByRole("radio")).toHaveCount(1);
    await expect(picker.getByRole("radio")).not.toBeChecked();
    await expect(picker.getByRole("alert")).toContainText(
      "selected business number is unavailable",
    );
    await expect(send).toBeDisabled();
    await expect(message).toHaveValue("Keep this draft");
    expect(sent).toEqual([]);
    await picker.getByRole("radio").check();
    await expect(picker.getByRole("radio")).toBeFocused();
    await expect(send).toBeEnabled();
    await send.click();
    await expect.poll(() => sent).toEqual(["/v26.0/1000000000000201/messages"]);
  });
}

for (const field of ["account_update", "phone_number_quality_update"]) {
  test(`${field} offers synthetic tests with catalog-driven phone selection`, async ({
    page,
  }) => {
    await useSnapshot(page, snapshot);
    let sent = false;
    await page.route("**/_palomar/webhook-tests/preview", async (route) => {
      const body = route.request().postDataJSON();
      expect(body.field).toBe(field);
      expect(body.phone_number_id).toBe(
        field === "phone_number_quality_update"
          ? "1000000000000201"
          : undefined,
      );
      await route.fulfill({
        status: 200,
        json: {
          body: JSON.stringify({ field }),
          endpoint: "http://receiver.test/app",
          subscribed: false,
        },
      });
    });
    await page.route("**/_palomar/webhook-tests", async (route) => {
      expect(route.request().postDataJSON().field).toBe(field);
      sent = true;
      await route.fulfill({ status: 200, json: { data: "management.test" } });
    });
    await page.goto("/portal/wabas/1000000000000101/webhooks");
    await page
      .getByRole("button", { name: `Test ${field}`, exact: true })
      .click();
    const dialog = page.getByRole("dialog", {
      name: `Test ${field}`,
      exact: true,
    });
    await expect(
      dialog.getByText("Test business number", { exact: true }),
    ).toHaveCount(field === "phone_number_quality_update" ? 1 : 0);
    await expect(dialog.getByLabel("Test payload preview")).toContainText(
      field,
    );
    await expect(dialog).toContainText("http://receiver.test/app");
    await dialog
      .getByRole("button", { name: "Send test event", exact: true })
      .click();
    await expect.poll(() => sent).toBe(true);
  });
}

test("redelivery marks the attempts it started and headers can be copied", async ({
  page,
}) => {
  const attempt = (number: number) => ({
    number,
    timestamp: "1700000000",
    duration_ms: 12,
    endpoint: "http://receiver.test/callback",
    status_code: 200,
    error: null,
  });
  const hook: Webhook = {
    id: "webhook.redeliver.1",
    waba_id: "1000000000000101",
    timestamp: "1700000000",
    status: "delivered",
    endpoint: "http://receiver.test/callback",
    attempts: [attempt(1)],
    total_attempts: 1,
    headers: { "X-Hub-Signature-256": `sha256=${"0".repeat(64)}` },
    body: '{"object":"whatsapp_business_account","entry":[]}',
  };
  await useSnapshot(page, {
    ...snapshot,
    data: { ...snapshot.data, webhooks: [hook] },
  });
  await page.route("**/_palomar/webhooks/*/redeliver", async (route) => {
    await route.fulfill({ status: 200, json: { success: true } });
    await page.evaluate(
      (hook) =>
        window.dispatchEvent(
          new CustomEvent("palomar:fixture-event", {
            detail: JSON.stringify({
              id: 2,
              type: "webhook_updated",
              data: hook,
            }),
          }),
        ),
      { ...hook, attempts: [attempt(1), attempt(2)], total_attempts: 2 },
    );
  });
  await page.goto("/portal/wabas/1000000000000101/webhooks");
  await expect(
    page.getByRole("button", { name: "Copy headers", exact: true }),
  ).toBeVisible();
  await page.getByRole("button", { name: "Redeliver", exact: true }).click();
  await expect(page.getByRole("status").getByText(/marked New/)).toBeVisible();
  const rows = page.locator(".delivery-details tbody tr");
  await expect(rows).toHaveCount(2);
  await expect(rows.nth(0)).not.toContainText("New");
  await expect(rows.nth(1)).toContainText("New");
});

for (const scope of ["app", "waba", "phone"]) {
  test(`saved ${scope} callback verification uses the new path without replacing configuration`, async ({
    page,
  }) => {
    const data = structuredClone(snapshot);
    data.data.subscriptions.app_callback = "http://receiver.test/app";
    data.data.subscriptions.bindings = [
      {
        app_id: data.data.app_id,
        waba_id: data.data.waba_id,
        subscribed: true,
        callback: "http://receiver.test/waba",
      },
    ];
    data.data.subscriptions.phone_callbacks = {
      "1000000000000201": "http://receiver.test/phone",
    };
    await useSnapshot(page, data);
    let verifications = 0;
    let writes = 0;
    await page.route("**/_palomar/webhook", async (route) => {
      writes++;
      await route.fulfill({
        status: 500,
        json: {
          error: { message: "Verification must not save configuration" },
        },
      });
    });
    await page.route("**/_palomar/webhook/verify", async (route) => {
      expect(route.request().method()).toBe("POST");
      expect(route.request().postDataJSON()).toEqual({
        scope,
        waba_id: data.data.waba_id,
        phone_number_id: "1000000000000201",
        verify_token: "fresh-token",
      });
      verifications++;
      await route.fulfill(
        verifications === 1
          ? { status: 200, json: { success: true } }
          : {
              status: 400,
              json: {
                error: {
                  message: "(#100) Invalid parameter",
                  error_data: { details: "Callback verification failed" },
                },
              },
            },
      );
    });
    await page.goto("/portal/wabas/1000000000000101/webhooks");
    await page
      .getByRole("combobox", { name: "Callback scope", exact: true })
      .selectOption(scope);
    await page
      .getByLabel("Verification token", { exact: true })
      .fill("fresh-token");
    const verify = page.getByRole("button", {
      name: "Verify again",
      exact: true,
    });
    await expect(verify).toBeEnabled();
    const configured = await page
      .locator(".callback-summary dt, .callback-summary dd")
      .allTextContents();
    await verify.click();
    await expect(
      page.getByRole("status").filter({
        hasText: "Saved callback answered the verification challenge",
      }),
    ).toBeVisible();
    await expect(page.getByLabel("Callback URL", { exact: true })).toHaveValue(
      "",
    );
    await verify.click();
    await expect(
      page
        .getByRole("alert")
        .filter({ hasText: "Callback verification failed" }),
    ).toBeVisible();
    await expect(
      page.locator(".callback-summary dt, .callback-summary dd"),
    ).toHaveText(configured);
    expect(verifications).toBe(2);
    expect(writes).toBe(0);
  });
}

for (const clipboard of ["missing", "denied", "success"]) {
  test(`API log expands with private request details and handles ${clipboard} clipboard`, async ({
    page,
  }) => {
    const request = {
      id: "palomar.review.1",
      waba_id: snapshot.data.waba_id,
      method: "POST",
      route: "/{version}/{id}/{edge}",
      edge: "messages",
      status: 400,
      timestamp: "1700000000",
      error: {
        code: 131026,
        message: "(#131026) Message undeliverable",
        details: "Unable to deliver message.",
      },
    };
    await useSnapshot(page, { ...snapshot, requests: [request] });
    await page.addInitScript((mode) => {
      const writes: string[] = [];
      Object.defineProperty(window, "reviewClipboardWrites", { value: writes });
      Object.defineProperty(navigator, "clipboard", {
        configurable: true,
        value:
          mode === "missing"
            ? undefined
            : {
                writeText: async (value: string) => {
                  if (mode === "denied") throw new Error("Clipboard denied");
                  writes.push(value);
                },
              },
      });
    }, clipboard);
    await page.goto("/portal/wabas/1000000000000101/api-log");
    const toggle = page.getByRole("button", {
      name: `Details for POST /{version}/{phone}/messages, ${request.id}`,
      exact: true,
    });
    await expect(toggle).toHaveAttribute("aria-expanded", "false");
    await expect(page.locator(".request-details")).toHaveCount(0);
    await toggle.click();
    await expect(toggle).toHaveAttribute("aria-expanded", "true");
    const details = page.locator(".request-details");
    await expect(details).toContainText(
      "POST /{version}/{phone}/messages → 400",
    );
    await expect(details).toContainText(request.waba_id);
    await expect(details).toContainText("fbtrace_id");
    await details
      .getByRole("button", { name: "Copy request ID", exact: true })
      .click();
    if (clipboard === "success") {
      await expect(
        details.getByRole("button", { name: "Copied", exact: true }),
      ).toBeVisible();
      expect(
        await page.evaluate(
          () =>
            (window as unknown as { reviewClipboardWrites: string[] })
              .reviewClipboardWrites,
        ),
      ).toEqual([request.id]);
    } else {
      const fallback = details.getByRole("textbox", {
        name: "Copy request ID: select the text and copy it",
        exact: true,
      });
      await expect(fallback).toHaveValue(request.id);
      expect(
        await fallback.evaluate((element: HTMLTextAreaElement) => [
          element.readOnly,
          element.selectionStart,
          element.selectionEnd,
        ]),
      ).toEqual([true, 0, request.id.length]);
      await details
        .getByRole("button", { name: "Copy error", exact: true })
        .click();
      await expect(
        details.getByRole("textbox", {
          name: "Copy error: select the text and copy it",
          exact: true,
        }),
      ).toHaveValue(JSON.stringify(request.error, null, 2));
    }
    await toggle.click();
    await expect(toggle).toHaveAttribute("aria-expanded", "false");
    await expect(details).toHaveCount(0);
  });
}

test("Flow portal preview preserves account drafts across navigation", async ({
  page,
}) => {
  await useSnapshot(page, snapshot);
  await page.goto("/portal/wabas/1000000000000101/flows");
  await page.getByLabel("Flow name", { exact: true }).fill("My survey");
  await page.getByText("Local static preview", { exact: true }).click();
  const player = page.locator(".flow-player");
  await player.getByLabel("Your name", { exact: true }).fill("Ana");
  await player.getByRole("button", { name: "Continue", exact: true }).click();
  await expect(player).toContainText("Ana");
  await player.getByLabel("These details are correct").check();
  await player.getByRole("button", { name: "Submit", exact: true }).click();
  await expect(
    page.getByText("Flow completed.", { exact: true }),
  ).toBeVisible();
  await page.getByRole("link", { name: "Templates", exact: true }).click();
  await page.getByRole("link", { name: "Flows", exact: true }).click();
  await expect(page.getByLabel("Flow name", { exact: true })).toHaveValue(
    "My survey",
  );
  await page.screenshot({
    path: "../local/flows/portal-desktop.png",
    fullPage: true,
  });
  await page.setViewportSize({ width: 390, height: 844 });
  await page.screenshot({
    path: "../local/flows/portal-mobile.png",
    fullPage: true,
  });
  expect(
    await page.evaluate(
      () => document.documentElement.scrollWidth <= innerWidth,
    ),
  ).toBe(true);
});

test("Flow choices show details and prevent disabled selections on mobile", async ({
  page,
}) => {
  const definition = await readFile(
    resolve("../tests/fixtures/choice-flow.json"),
    "utf8",
  );
  await useSnapshot(page, snapshot);
  await page.goto("/portal/wabas/1000000000000101/flows");
  await page.getByLabel("Flow JSON definition").fill(definition);
  await page.getByText("Local static preview", { exact: true }).click();
  const player = page.locator(".flow-player");
  // A Dropdown opens its options as a page, like WhatsApp.
  await player.getByRole("button", { name: "Delivery", exact: true }).click();
  const deliveries = player.getByRole("listbox", { name: "Delivery" });
  await expect(
    deliveries.getByRole("option", { name: /Unavailable/ }),
  ).toHaveAttribute("aria-disabled", "true");
  await deliveries.getByRole("option", { name: /Standard/ }).click();
  await expect(
    player.getByRole("button", { name: "Delivery Standard", exact: true }),
  ).toBeVisible();
  const radios = player.getByRole("group", { name: "Service", exact: false });
  const extras = player.getByRole("group", { name: "Extras", exact: false });
  await expect(
    radios.getByRole("radio", { name: /Unavailable/ }),
  ).toBeDisabled();
  await expect(
    extras.getByRole("checkbox", { name: /Unavailable/ }),
  ).toBeDisabled();
  await expect(radios).toContainText("Next business day");
  await expect(radios).toContainText("$10");
  await radios.getByRole("radio", { name: /Express/ }).focus();
  await page.keyboard.press("Space");
  await expect(radios.getByRole("radio", { name: /Express/ })).toBeChecked();
  await extras.getByRole("checkbox", { name: /Standard/ }).check();
  await page.setViewportSize({ width: 390, height: 844 });
  await player.scrollIntoViewIfNeeded();
  await page.screenshot({
    path: "../local/flows/choices-mobile.png",
    fullPage: true,
  });
  expect(
    await page.evaluate(
      () => document.documentElement.scrollWidth <= innerWidth,
    ),
  ).toBe(true);
  await player.getByRole("button", { name: "Submit", exact: true }).click();
  const result = page.locator(".flow-result");
  await expect(result).toContainText("Flow completed.");
  await expect(result).toContainText('"service": "express"');
});

test("simulator completes a Flow with immutable context and supports Escape", async ({
  page,
}) => {
  const message: Message = {
    id: "wamid.flow",
    phone_number_id: "1000000000000201",
    wa_id: "15551230001",
    direction: "outbound",
    body: "Please complete this survey.",
    status: "delivered",
    timestamp: "1700000000",
    error: null,
    callback_data: null,
    reply_to: null,
    flow: {
      id: "1000000000000501",
      name: "Customer survey",
      mode: "draft",
      token: "token",
      header: null,
      footer: null,
      cta: "Open survey",
      screen: "DETAILS",
      data: {},
      definition: JSON.parse(flowSample),
    },
  };
  await useSnapshot(page, {
    ...snapshot,
    data: { ...snapshot.data, messages: [message] },
  });
  let sent = 0;
  await page.route(
    "**/_palomar/sessions/15551230001/messages",
    async (route) => {
      expect(route.request().postDataJSON()).toEqual({
        phone_number_id: "1000000000000201",
        type: "flow_completion",
        context: { message_id: message.id },
        flow_completion: {
          steps: [
            { screen: "DETAILS", form: { name: "Ana" } },
            { screen: "CONFIRM", form: { confirmed: true } },
          ],
        },
      });
      sent++;
      await route.fulfill({ status: 200, json: { data: {} } });
    },
  );
  await page.goto("/simulator");
  const phone = page.getByRole("article", { name: "Ana's simulated phone" });
  await phone.getByRole("button", { name: "Open survey", exact: true }).click();
  await expect(page.getByRole("dialog")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await phone.getByRole("button", { name: "Open survey", exact: true }).click();
  const dialog = page.getByRole("dialog");
  // The chat screen keeps WhatsApp styling, but the Flow form gets full-width fields.
  const [field, form] = await Promise.all([
    dialog.getByLabel("Your name", { exact: true }).boundingBox(),
    dialog.locator(".flow-player form").boundingBox(),
  ]);
  expect(field!.width).toBeGreaterThan(form!.width * 0.9);
  await dialog.getByLabel("Your name", { exact: true }).fill("Ana");
  await dialog.getByRole("button", { name: "Continue", exact: true }).click();
  await dialog.getByRole("button", { name: "Back", exact: true }).click();
  await expect(dialog.getByLabel("Your name", { exact: true })).toHaveValue(
    "Ana",
  );
  await dialog.getByRole("button", { name: "Continue", exact: true }).click();
  await dialog.getByLabel("These details are correct").check();
  await page.setViewportSize({ width: 390, height: 844 });
  await page.screenshot({
    path: "../local/flows/simulator-mobile.png",
    fullPage: true,
  });
  await dialog.getByRole("button", { name: "Submit", exact: true }).click();
  await expect(dialog).toHaveCount(0);
  expect(sent).toBe(1);
  // The completed Flow reads like WhatsApp's: "Response sent" for its Flow.
  const reply: Message = {
    ...message,
    id: "wamid.flow.reply",
    direction: "inbound",
    body: "Sent",
    flow: undefined,
    reply_to: message.id,
    rich: {
      type: "nfm_reply",
      data: {
        name: "flow",
        body: "Sent",
        response_json: JSON.stringify({ flow_token: "token", name: "Ana" }),
      },
    },
  };
  await page.evaluate(
    (event) =>
      window.dispatchEvent(
        new CustomEvent("palomar:fixture-event", {
          detail: JSON.stringify(event),
        }),
      ),
    { id: 2, type: "message_changed", data: reply },
  );
  const card = phone.locator(".flow-response");
  await expect(card).toContainText("Response sent");
  await expect(card).toContainText("Open survey");
  await expect(phone.getByText("Sent", { exact: true })).toHaveCount(0);
  await card.getByText("View response", { exact: true }).click();
  await expect(card).toContainText("Ana");
  await expect(card).not.toContainText("token");
});

test("Flow portal saves authenticated JSON assets and manages lifecycle", async ({
  page,
}) => {
  const id = "2000000000000010";
  let asset = flowSample;
  let flow = {
    id,
    waba_id: "1000000000000101",
    name: "Saved survey",
    categories: ["SURVEY"],
    status: "DRAFT" as const,
    asset_bytes: flowSample.length,
    asset_revision: 0,
    updated_at: 1700000000,
    validation_errors: [],
  };
  let eventId = 2,
    uploads = 0;
  async function changed() {
    await page.evaluate(
      (event) =>
        window.dispatchEvent(
          new CustomEvent("palomar:fixture-event", {
            detail: JSON.stringify(event),
          }),
        ),
      { id: eventId++, type: "flow_changed", data: flow },
    );
  }
  await useSnapshot(page, {
    ...snapshot,
    data: { ...snapshot.data, flows: { [id]: flow } },
  });
  await page.route(`**/_palomar/flows/${id}/asset`, async (route) => {
    expect(route.request().headers().authorization).toBe(
      "Bearer EMULATOR_TOKEN",
    );
    await route.fulfill({
      status: 200,
      contentType: "application/json",
      body: asset,
    });
  });
  await page.route(`**/v26.0/${id}`, async (route) => {
    expect(route.request().method()).toBe("POST");
    expect(route.request().headers().authorization).toBe(
      "Bearer EMULATOR_TOKEN",
    );
    expect(route.request().postDataJSON()).toEqual({
      name: "Updated survey",
      categories: ["SURVEY"],
    });
    flow = { ...flow, name: "Updated survey" };
    await route.fulfill({ status: 200, json: { success: true } });
  });
  await page.route(`**/v26.0/${id}/assets`, async (route) => {
    const body = route.request().postData()!;
    expect(route.request().headers()["content-type"]).toContain(
      "multipart/form-data",
    );
    expect(body).toContain('name="asset_type"');
    expect(body).toContain("FLOW_JSON");
    expect(body).toContain(flowSample + "\n");
    uploads++;
    asset = flowSample + "\n";
    flow = {
      ...flow,
      asset_bytes: asset.length,
      asset_revision: flow.asset_revision + 1,
      updated_at: flow.updated_at + 1,
    };
    await route.fulfill({
      status: 200,
      json: { success: true, validation_errors: [] },
    });
    await changed();
  });
  let published = false;
  await page.route(`**/v26.0/${id}/publish`, async (route) => {
    published = true;
    await route.fulfill({ status: 200, json: { success: true } });
  });
  await page.goto("/portal/wabas/1000000000000101/flows");
  await page.getByLabel("Flow to edit").selectOption(id);
  await expect(page.getByLabel("Flow JSON definition")).toHaveValue(flowSample);
  await page.getByLabel("Flow name", { exact: true }).fill("Updated survey");
  await page.getByLabel("Flow JSON definition").fill(flowSample + "\n");
  await page
    .getByRole("button", { name: "Save Flow draft", exact: true })
    .click();
  await expect(
    page.getByText(
      "Flow draft saved. Check validation errors before publishing.",
      { exact: true },
    ),
  ).toBeVisible();
  expect(uploads).toBe(1);
  await expect(page.getByLabel("Flow JSON definition")).toHaveValue(asset);
  await page.getByRole("button", { name: "Publish Flow", exact: true }).click();
  await expect(
    page.getByRole("dialog", { name: "Publish Updated survey?" }),
  ).toBeVisible();
  await page
    .getByRole("button", { name: "Confirm publish", exact: true })
    .click();
  await expect(page.getByRole("dialog")).toHaveCount(0);
  expect(published).toBe(true);
});

test("endpoint Flow dialog uses server revisions for INIT, BACK and completion", async ({
  page,
}) => {
  const message: Message = {
    id: "wamid.endpoint",
    phone_number_id: "1000000000000201",
    wa_id: "15551230001",
    direction: "outbound",
    body: "Endpoint form",
    status: "delivered",
    timestamp: "1700000000",
    error: null,
    callback_data: null,
    reply_to: null,
    flow: {
      id: "2000000000000010",
      name: "Endpoint survey",
      mode: "published",
      token: "form-token",
      cta: "Open endpoint form",
      header: null,
      footer: null,
      screen: "DETAILS",
      data: {},
      definition: JSON.parse(endpointSample),
      endpoint: true,
      init: true,
    },
  };
  await useSnapshot(page, {
    ...snapshot,
    data: { ...snapshot.data, messages: [message] },
  });
  let index = 0;
  await page.route(
    "**/_palomar/flow-messages/wamid.endpoint",
    async (route) => {
      const body = route.request().postDataJSON();
      expect(body.phone_number_id).toBe(message.phone_number_id);
      expect(body.wa_id).toBe(message.wa_id);
      const actions = ["open", "submit", "back", "submit", "submit"];
      expect(body.action).toBe(actions[index]);
      if (index > 0) {
        expect(body.revision).toBe(index);
        expect(body.session).toBe("form-1");
      }
      if (body.action === "submit")
        expect(body.form).toEqual(index === 4 ? {} : { name: "Ana" });
      index++;
      if (index === 5) {
        await route.fulfill({
          status: 200,
          json: {
            data: {
              session: null,
              revision: 0,
              step: 0,
              complete: true,
              back: false,
              completion_pending: false,
              frame: null,
            },
          },
        });
        await page.evaluate(
          (message) =>
            window.dispatchEvent(
              new CustomEvent("palomar:fixture-event", {
                detail: JSON.stringify({
                  id: 2,
                  type: "message_changed",
                  data: {
                    ...message,
                    flow: { ...message.flow, completed: true },
                  },
                }),
              }),
            ),
          message,
        );
        return;
      }
      const details = index === 1 || index === 3;
      await route.fulfill({
        status: 200,
        json: {
          data: {
            session: "form-1",
            revision: index,
            step: details ? 1 : 2,
            complete: false,
            back: !details,
            completion_pending: false,
            frame: {
              screen: details ? "DETAILS" : "CONFIRM",
              data: details
                ? { name: index === 3 ? "Ana" : "" }
                : { name: "Ana", summary: "Hello Ana" },
              form: {},
            },
          },
        },
      });
    },
  );
  await page.goto("/simulator");
  const phone = page.getByRole("article", { name: "Ana's simulated phone" });
  await phone
    .getByRole("button", { name: "Open endpoint form", exact: true })
    .click();
  const dialog = page.getByRole("dialog", { name: "Endpoint survey" });
  await dialog.getByLabel("Your name", { exact: true }).fill("Ana");
  await dialog.getByRole("button", { name: "Continue", exact: true }).click();
  await expect(dialog).toContainText("Hello Ana");
  await dialog.getByRole("button", { name: "Back", exact: true }).click();
  await expect(dialog.getByLabel("Your name", { exact: true })).toHaveValue(
    "Ana",
  );
  await dialog.getByRole("button", { name: "Continue", exact: true }).click();
  await page.setViewportSize({ width: 390, height: 844 });
  await page.screenshot({
    path: "../local/flows/endpoint-mobile.png",
    fullPage: true,
  });
  await dialog.getByRole("button", { name: "Submit", exact: true }).click();
  await expect(dialog).toHaveCount(0);
  // WhatsApp keeps the button's label and greys it once answered.
  await expect(
    phone.getByRole("button", { name: "Open endpoint form", exact: true }),
  ).toBeDisabled();
  expect(index).toBe(5);
});

test("closing an endpoint Flow cancels its pending INIT and reopening starts afresh", async ({
  page,
}) => {
  const message: Message = {
    id: "wamid.pending",
    phone_number_id: "1000000000000201",
    wa_id: "15551230001",
    direction: "outbound",
    body: "Endpoint form",
    status: "delivered",
    timestamp: "1700000000",
    error: null,
    callback_data: null,
    reply_to: null,
    flow: {
      id: "2000000000000010",
      name: "Endpoint survey",
      mode: "published",
      token: "form-token",
      cta: "Open endpoint form",
      header: null,
      footer: null,
      screen: "DETAILS",
      data: {},
      definition: JSON.parse(endpointSample),
      endpoint: true,
      init: true,
    },
  };
  await useSnapshot(page, {
    ...snapshot,
    data: { ...snapshot.data, messages: [message] },
  });
  let opens = 0;
  // The endpoint never answers, so INIT stays pending until the browser aborts it.
  await page.route("**/_palomar/flow-messages/wamid.pending", async () => {
    opens++;
  });
  await page.goto("/simulator");
  const phone = page.getByRole("article", { name: "Ana's simulated phone" });
  const button = phone.getByRole("button", {
    name: "Open endpoint form",
    exact: true,
  });
  await button.click();
  const dialog = page.getByRole("dialog", { name: "Endpoint survey" });
  await expect(dialog).toBeVisible();
  await expect.poll(() => opens).toBe(1);
  await page.keyboard.press("Escape");
  await expect(dialog).toHaveCount(0);
  // Before the fix, the shared open stayed pending and a reopen reused it.
  await button.click();
  await expect.poll(() => opens).toBe(2);
});

test("Flow public key setup uses the account credential and refreshes saved state", async ({
  page,
}) => {
  await useSnapshot(page, snapshot);
  const fixture = JSON.parse(
    await readFile(resolve("../tests/fixtures/flow-crypto.json"), "utf8"),
  ) as { public_key: string };
  let stored = false;
  await page.route(
    "**/v26.0/1000000000000201/whatsapp_business_encryption",
    async (route) => {
      expect(route.request().headers().authorization).toBe(
        "Bearer EMULATOR_TOKEN",
      );
      if (route.request().method() === "POST") {
        expect(route.request().postDataJSON()).toEqual({
          business_public_key: fixture.public_key,
        });
        stored = true;
        await route.fulfill({ status: 200, json: { success: true } });
      } else
        await route.fulfill({
          status: 200,
          json: stored
            ? {
                business_public_key: fixture.public_key,
                business_public_key_signature_status: "VALID",
              }
            : {},
        });
    },
  );
  await page.goto("/portal/wabas/1000000000000101/flows");
  await page.getByText("Endpoint encryption keys", { exact: true }).click();
  await expect(
    page.getByText("No public key registered for this phone.", { exact: true }),
  ).toBeVisible();
  await page.getByLabel("RSA public key (PEM)").fill(fixture.public_key);
  await page
    .getByRole("button", { name: "Register public key", exact: true })
    .click();
  await expect(
    page.getByText("Public key registered (local validation).", {
      exact: true,
    }),
  ).toBeVisible();
  expect(stored).toBe(true);
});

test("template and Flow results appear beside the control that sent them", async ({
  page,
}) => {
  await useSnapshot(page, snapshot);
  await page.route("**/v26.0/1000000000000101/message_templates", (route) =>
    route.fulfill({
      status: 400,
      json: {
        error: {
          message: "(#131009) Parameter value is not valid",
          type: "OAuthException",
          code: 131009,
          error_data: {
            messaging_product: "whatsapp",
            details: "A variable body requires an example.",
          },
          fbtrace_id: "trace",
        },
      },
    }),
  );
  await page.goto("/portal/wabas/1000000000000101/templates");
  const create = page.locator("details.disclosure", {
    has: page.getByText("Create a template", { exact: true }),
  });
  await create
    .getByRole("textbox", { name: "Template name", exact: true })
    .fill("needs_example");
  await create
    .getByRole("textbox", { name: "Body", exact: true })
    .fill("Hello there");
  await create
    .getByRole("button", { name: "Create template", exact: true })
    .click();
  const alert = create.getByRole("alert");
  await expect(alert).toContainText("A variable body requires an example.");
  await expect(alert).toBeInViewport();

  await page.route("**/v26.0/1000000000000101/flows", (route) =>
    route.fulfill({ status: 200, json: { id: "3000000000000077" } }),
  );
  await page.goto("/portal/wabas/1000000000000101/flows");
  await page.getByLabel("Flow name", { exact: true }).fill("Quick survey");
  await page.getByRole("button", { name: "Create Flow", exact: true }).click();
  const created = page.getByText(
    "Flow created and selected. Publish it to send it.",
    {
      exact: true,
    },
  );
  await expect(created).toBeInViewport();
  // The new Flow is selected; it shows once the live snapshot includes it.
  await expect(
    page.getByText(/Waiting for this Flow in the live account view/),
  ).toBeVisible();
});

test("portal navigation opens each page at the top", async ({ page }) => {
  await useSnapshot(page, snapshot);
  await page.setViewportSize({ width: 1280, height: 600 });
  await page.goto("/portal/wabas/1000000000000101/templates");
  await page.evaluate(() => window.scrollTo(0, document.body.scrollHeight));
  expect(await page.evaluate(() => window.scrollY)).toBeGreaterThan(0);
  await page.getByRole("link", { name: "Media", exact: true }).click();
  await expect(page).toHaveURL(/\/media$/);
  await expect.poll(() => page.evaluate(() => window.scrollY)).toBe(0);
});

test("template sender falls back after the chosen template is deleted", async ({
  page,
}) => {
  const approved = (id: string, name: string) => ({
    waba_id: "1000000000000101",
    id,
    name,
    language: "en_US",
    category: "UTILITY" as const,
    parameter_format: "POSITIONAL" as const,
    status: "APPROVED" as const,
    rejected_reason: null,
    components: [{ type: "BODY" as const, text: `Hello from ${name}` }],
  });
  await useSnapshot(page, {
    ...snapshot,
    data: {
      ...snapshot.data,
      templates: {
        "2000000000000001": approved("2000000000000001", "first_note"),
        "2000000000000002": approved("2000000000000002", "second_note"),
      },
    },
  });
  await page.goto("/portal/wabas/1000000000000101/templates");
  const sender = page.locator("details.disclosure", {
    has: page.getByText("Send an approved template", { exact: true }),
  });
  await sender.getByRole("radio", { name: /second_note/ }).check();
  await page.evaluate(() =>
    window.dispatchEvent(
      new CustomEvent("palomar:fixture-event", {
        detail: JSON.stringify({
          id: 2,
          type: "template_deleted",
          data: "2000000000000002",
        }),
      }),
    ),
  );
  await expect(sender.getByRole("radio", { name: /second_note/ })).toHaveCount(
    0,
  );
  await expect(sender.getByRole("radio", { name: /first_note/ })).toBeChecked();
  await expect(
    sender.getByText("The selected template is no longer approved."),
  ).toHaveCount(0);
});

test("message history shows each message's live status", async ({ page }) => {
  await useSnapshot(page, snapshot);
  await page.goto("/portal");
  await page.getByRole("link", { name: "Messages", exact: true }).click();
  const history = page.locator("section").filter({
    has: page.getByRole("heading", { name: "Message history", exact: true }),
  });
  await expect(history.getByText("No messages yet.")).toBeVisible();
  const phone = Object.keys(snapshot.data.phone_numbers)[0]!;
  const push = (id: number, status: string) =>
    page.evaluate(
      ({ id, status, phone }) => {
        window.dispatchEvent(
          new CustomEvent("palomar:fixture-event", {
            detail: JSON.stringify({
              id,
              type: "message_changed",
              data: {
                id: "wamid.history",
                phone_number_id: phone,
                wa_id: "15550001111",
                direction: "outbound",
                body: "Order shipped",
                status,
                timestamp: "1700000000",
                error: null,
                callback_data: null,
                reply_to: null,
              },
            }),
          }),
        );
      },
      { id, status, phone },
    );
  await push(2, "sent");
  const row = history.getByRole("row").filter({ hasText: "wamid.history" });
  await expect(row).toContainText("Order shipped");
  await expect(row).toContainText("sent");
  await push(3, "read");
  await expect(row).toContainText("read");
  await expect(history.getByRole("row")).toHaveCount(2);
  await history.getByRole("combobox").selectOption("failed");
  await expect(
    history.getByText("No messages match this filter."),
  ).toBeVisible();
});

test("paperclip uploads a chosen file and sends it as the user", async ({
  page,
}) => {
  await useSnapshot(page, snapshot);
  let uploaded = "";
  let sent: unknown = null;
  await page.route("**/_palomar/media?*", async (route) => {
    expect(route.request().method()).toBe("POST");
    expect(
      new URL(route.request().url()).searchParams.get("phone_number_id"),
    ).toBe("1000000000000201");
    expect(route.request().headers()["authorization"]).toBeUndefined();
    uploaded = route.request().postData() ?? "";
    await route.fulfill({ status: 200, json: { id: "777000111" } });
  });
  await page.route(
    "**/_palomar/sessions/15551230001/messages",
    async (route) => {
      sent = route.request().postDataJSON();
      await route.fulfill({ status: 200, json: { data: {} } });
    },
  );
  await page.goto("/simulator");
  const phone = page.getByRole("article", { name: "Ana's simulated phone" });
  const chooser = page.waitForEvent("filechooser");
  await phone
    .getByRole("button", { name: "Attach media as Ana", exact: true })
    .click();
  await (
    await chooser
  ).setFiles({
    name: "receipt.pdf",
    mimeType: "application/pdf",
    buffer: Buffer.from("%PDF-1.4 test"),
  });
  await expect.poll(() => sent).not.toBeNull();
  expect(uploaded).toContain('filename="receipt.pdf"');
  expect(sent).toMatchObject({
    phone_number_id: "1000000000000201",
    type: "document",
    document: { id: "777000111" },
  });
});

test("paperclip explains an unsupported file without uploading it", async ({
  page,
}) => {
  await useSnapshot(page, snapshot);
  let uploads = 0;
  await page.route("**/_palomar/media?*", async (route) => {
    uploads += 1;
    await route.abort();
  });
  await page.goto("/simulator");
  const phone = page.getByRole("article", { name: "Ana's simulated phone" });
  const chooser = page.waitForEvent("filechooser");
  await phone
    .getByRole("button", { name: "Attach media as Ana", exact: true })
    .click();
  await (
    await chooser
  ).setFiles({
    name: "animation.gif",
    mimeType: "image/gif",
    buffer: Buffer.from("GIF89a"),
  });
  await expect(
    phone.getByText(/animation\.gif is not a media type/),
  ).toBeVisible();
  expect(uploads).toBe(0);
});

test("large instances stay searchable in the portal and simulator", async ({
  page,
}) => {
  const large = scaledSnapshot(60);
  await useSnapshot(page, large);
  await page.goto("/portal");
  // The topbar becomes one searchable field instead of a long select plus Find.
  const switcher = page.getByRole("combobox", { name: "Active WABA" });
  await expect(page.getByRole("button", { name: "Find a WABA" })).toHaveCount(
    0,
  );
  await switcher.click();
  await switcher.fill("waba 042");
  await expect(page.getByRole("option")).toHaveCount(1);
  await page.keyboard.press("Enter");
  await expect(page).toHaveURL(/\/portal\/wabas\/2000000000001042\/overview/);
  await expect(switcher).toHaveValue("Seed WABA 042 · 1042");
  // Escape closes the list and keeps the current account.
  await switcher.click();
  await switcher.fill("seed");
  await expect(page.getByText(/10 more; keep typing/)).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("listbox")).toHaveCount(0);
  await expect(switcher).toHaveValue("Seed WABA 042 · 1042");

  await page.goto("/simulator");
  const rail = page.locator(".session-rail");
  await expect(rail.getByRole("button", { name: /All users/ })).toHaveCount(0);
  await expect(rail.getByText(/Search to narrow the list/)).toBeVisible();
  await expect(rail.getByText("Showing 50 of 62 users")).toBeVisible();
  // 10 matches are too many to compare; one match can be shown side by side.
  await rail.getByRole("searchbox").fill("User 05");
  const compare = rail.getByRole("button", { name: /Matches side by side/ });
  await expect(compare).toHaveCount(0);
  await rail.getByRole("searchbox").fill("User 055");
  await expect(compare).toContainText("1");
  await compare.click();
  await expect(page.getByRole("article")).toHaveCount(1);
  await expect(
    page.getByRole("article", { name: "User 055's simulated phone" }),
  ).toBeVisible();

  // The business number is picked by typing, from all 61 numbers.
  await rail.getByRole("searchbox").fill("");
  await rail.getByRole("button", { name: /User 001/ }).click();
  const phone = page.getByRole("article", {
    name: "User 001's simulated phone",
  });
  const business = phone.getByRole("combobox", {
    name: "Business number for User 001",
  });
  await business.click();
  await business.fill("0200007");
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Enter");
  await expect(phone.locator(".chat-header h2")).toHaveText("Seed WABA 007");

  await phone.getByRole("button", { name: "Open chats for User 001" }).click();
  const chats = phone.getByRole("group", { name: "Chats for User 001" });
  await chats
    .getByRole("searchbox", { name: "Search chats for User 001" })
    .fill("WABA 033");
  await expect(chats.locator(".whatsapp-chat-row")).toHaveCount(1);
  await chats.locator(".whatsapp-chat-row").click();
  await expect(phone.locator(".chat-header h2")).toHaveText("Seed WABA 033");
  await page.setViewportSize({ width: 390, height: 844 });
  expect(
    await page.evaluate(
      () => document.documentElement.scrollWidth <= window.innerWidth,
    ),
  ).toBe(true);
});

test("many numbers on one account are filtered and managed one at a time", async ({
  page,
}) => {
  const large = scaledSnapshot(60);
  for (const phone of Object.values(large.data.phone_numbers))
    phone.waba_id = "1000000000000101";
  await useSnapshot(page, large);
  await page.goto("/portal/wabas/1000000000000101/phones");
  const filter = page.getByLabel("Filter business numbers");
  await filter.fill("0200042");
  const toggle = page.getByRole("button", {
    name: "Manage Seed WABA 042 · +15550200042",
  });
  await expect(page.locator(".phone-table tbody tr")).toHaveCount(1);
  await toggle.click();
  await expect(toggle).toHaveAttribute("aria-expanded", "true");
  await expect(
    page.getByRole("heading", { name: "Seed WABA 042 · +15550200042" }),
  ).toBeVisible();
  await expect(
    page.getByRole("button", { name: "Deregister number" }),
  ).toBeVisible();
  await toggle.click();
  await expect(
    page.getByRole("button", { name: "Deregister number" }),
  ).toHaveCount(0);
  await page.setViewportSize({ width: 390, height: 844 });
  await toggle.click();
  expect(
    await page.evaluate(
      () => document.documentElement.scrollWidth <= window.innerWidth,
    ),
  ).toBe(true);
});

test("portal requests a display name, reviews it and hides the number from search", async ({
  page,
}) => {
  await useSnapshot(page, snapshot);
  const graph: unknown[] = [];
  const reviews: unknown[] = [];
  await page.route("**/v26.0/1000000000000201", async (route) => {
    graph.push(route.request().postDataJSON());
    await route.fulfill({ json: { success: true } });
  });
  await page.route(
    "**/_palomar/phone_numbers/1000000000000201/name_review",
    async (route) => {
      reviews.push(route.request().postDataJSON());
      await route.fulfill({ json: { success: true } });
    },
  );
  await page.goto("/portal/wabas/1000000000000101/phones");
  await page.getByText("Display name and search").click();
  const request = page.getByRole("button", { name: "Request name change" });
  await page.getByLabel("New display name").fill("L");
  await expect(request).toBeDisabled();
  await page.getByLabel("New display name").fill("  Lucky Shrub ");
  await request.click();
  await expect(page.getByText("Name change requested.")).toBeVisible();
  // The radio follows live state, so it stays on Visible until the server reports back.
  await page.getByRole("radio", { name: /Hidden/ }).click();
  await expect
    .poll(() => graph)
    .toEqual([
      { new_display_name: "Lucky Shrub" },
      { search_visibility: "HIDDEN" },
    ]);

  const settings = snapshot.data.phone_settings["1000000000000201"]!;
  await page.evaluate((settings) => {
    window.dispatchEvent(
      new CustomEvent("palomar:fixture-event", {
        detail: JSON.stringify({
          id: 2,
          type: "phone_changed",
          data: {
            ...settings,
            phone_number_id: "1000000000000201",
            name_change: {
              display_name: "Lucky Shrub",
              status: "PENDING_REVIEW",
            },
          },
        }),
      }),
    );
  }, settings);
  await expect(page.getByText("is waiting for review")).toBeVisible();
  await page
    .getByLabel("Reason to decline")
    .selectOption("NAME_NOT_CONSISTENT");
  await page.getByRole("button", { name: "Decline name" }).click();
  await expect
    .poll(() => reviews)
    .toEqual([
      { decision: "REJECTED", rejection_reason: "NAME_NOT_CONSISTENT" },
    ]);
});

test("the recovery notice keeps its message and button apart", async ({
  page,
}) => {
  await useSnapshot(page, snapshot);
  await page.goto("/portal/wabas/1000000000000101/media");
  await page.evaluate((state) => {
    window.dispatchEvent(
      new CustomEvent("palomar:fixture-event", {
        detail: JSON.stringify({
          id: 2,
          type: "snapshot",
          data: { state, missed_events: 3 },
        }),
      }),
    );
  }, snapshot);
  const notice = page
    .getByRole("status")
    .filter({ hasText: "Nothing was lost" });
  const dismiss = notice.getByRole("button", {
    name: "Dismiss recovery notice",
  });
  await expect(dismiss).toHaveText("Dismiss");
  const text = await notice.locator("span").first().boundingBox();
  const button = await dismiss.boundingBox();
  const box = await notice.boundingBox();
  // On a wide screen the button sits at the far end, clear of the message.
  expect(button!.x - (text!.x + text!.width)).toBeGreaterThanOrEqual(12);
  expect(box!.x + box!.width - (button!.x + button!.width)).toBeLessThan(24);
  await notice.screenshot({ path: "../local/recovery-notice.png" });
  await page.setViewportSize({ width: 390, height: 844 });
  await notice.screenshot({ path: "../local/recovery-notice-mobile.png" });
  await dismiss.click();
  await expect(notice).toHaveCount(0);
});

test("a single-user link opens WhatsApp in a browser view and a mobile view", async ({
  page,
}) => {
  await useSnapshot(page, snapshot);
  const sent: unknown[] = [];
  await page.route(
    "**/_palomar/sessions/15551230001/messages",
    async (route) => {
      sent.push(route.request().postDataJSON());
      await route.fulfill({ status: 200, json: { data: {} } });
    },
  );
  await page.setViewportSize({ width: 1280, height: 800 });
  await page.goto("/simulator/users/15551230001");
  const app = page.getByRole("article", { name: "Ana's WhatsApp" });
  // Browser view: the chat list sits beside an empty conversation pane.
  await expect(page.getByRole("button", { name: "Browser" })).toHaveAttribute(
    "aria-pressed",
    "true",
  );
  await expect(app.getByText("Choose a chat to start")).toBeVisible();
  await expect(
    page.getByRole("link", { name: "Developer portal" }),
  ).toHaveCount(0);
  await app.locator(".whatsapp-chat-row").first().click();
  await expect(page).toHaveURL(/phone=1000000000000201/);
  const composer = app.getByLabel("Message from Ana", { exact: true });
  const list = await app.locator(".web-sidebar").boundingBox();
  const chat = await composer.boundingBox();
  expect(chat!.x).toBeGreaterThan(list!.x + list!.width - 1);
  await composer.fill("Hello from the link");
  await page.keyboard.press("Enter");
  await expect.poll(() => sent.length).toBe(1);
  expect(sent[0]).toMatchObject({
    phone_number_id: "1000000000000201",
    text: { body: "Hello from the link" },
  });

  // The switch pins the mobile view in the link; the phone opens on its chat list.
  await page.getByRole("button", { name: "Mobile" }).click();
  await expect(page).toHaveURL(/view=mobile/);
  await expect(app.locator(".web-sidebar")).toHaveCount(0);
  await expect(
    app.getByLabel("Message from Ana", { exact: true }),
  ).toBeVisible();
  await app.getByRole("button", { name: "Open chats for Ana" }).click();
  await expect(app.locator(".whatsapp-chat-row")).toHaveCount(1);

  // On a phone-sized screen the link follows the screen without a pinned view.
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto("/simulator/users/15551230001");
  await expect(page.getByRole("button", { name: "Mobile" })).toHaveAttribute(
    "aria-pressed",
    "true",
  );
  await app.locator(".whatsapp-chat-row").first().click();
  await expect(
    app.getByLabel("Message from Ana", { exact: true }),
  ).toBeVisible();
  expect(
    await page.evaluate(
      () => document.documentElement.scrollWidth <= window.innerWidth,
    ),
  ).toBe(true);
});

test("a single-user link to a missing user says so", async ({ page }) => {
  await useSnapshot(page, snapshot);
  await page.goto("/simulator/users/15559990000");
  await expect(
    page.getByRole("heading", { name: "This simulated user isn’t available" }),
  ).toBeVisible();
  await expect(page.getByRole("link", { name: "simulator" })).toHaveAttribute(
    "href",
    "/simulator",
  );
});

test("a single-user link to a missing account cannot send to another one", async ({
  page,
}) => {
  await useSnapshot(page, snapshot);
  await page.goto("/simulator/users/15551230001?waba=999999&view=mobile");
  await expect(
    page.getByRole("heading", { name: "This account isn’t available" }),
  ).toBeVisible();
  await expect(
    page.getByLabel("Message from Ana", { exact: true }),
  ).toHaveCount(0);
  await expect(page.locator(".whatsapp-chat-row")).toHaveCount(0);
});

test("standalone QR links choose their owner and retain prefill across views and chats", async ({
  page,
}) => {
  const state = scaledSnapshot(2);
  const phone = "2000000000002002";
  const other = "2000000000002001";
  const waba = state.data.phone_numbers[phone]!.waba_id;
  state.data.phone_numbers[other]!.waba_id = waba;
  const qr = {
    code: "QRCODE12345678",
    phone_number_id: phone,
    prefilled_message: "Hello from this QR",
    deep_link_url: "https://wa.me/message/QRCODE12345678",
  };
  state.data.qr_codes[qr.code] = qr;
  await useSnapshot(page, state);
  await page.goto(`/simulator/users/15551230001?qr=${qr.code}&view=web`);
  await expect(
    page.getByRole("combobox", { name: "Account", exact: true }),
  ).toHaveValue(waba);
  const composer = page.getByLabel("Message from Ana", { exact: true });
  await expect(composer).toHaveValue(qr.prefilled_message);

  await page.getByRole("button", { name: "Mobile", exact: true }).click();
  await expect(page).toHaveURL(new RegExp(`qr=${qr.code}`));
  await expect(composer).toHaveValue(qr.prefilled_message);

  await page.getByRole("button", { name: "Open chats for Ana" }).click();
  await page
    .locator(".whatsapp-chat-row")
    .filter({ hasText: "Seed WABA 001" })
    .click();
  await expect(page).toHaveURL(new RegExp(`phone=${other}`));
  await expect(page).toHaveURL(new RegExp(`qr=${qr.code}`));
  await expect(composer).toHaveValue("");
  await page.getByRole("button", { name: "Browser", exact: true }).click();
  await expect(composer).toHaveValue("");
  await page
    .locator(".whatsapp-chat-row")
    .filter({ has: page.getByText("Seed WABA 002", { exact: true }) })
    .click();
  await expect(composer).toHaveValue(qr.prefilled_message);
  await expect(page).toHaveURL(new RegExp(`phone=${phone}`));
});

test("simulator phones link to their own window", async ({ page }) => {
  await useSnapshot(page, snapshot);
  await page.goto("/simulator");
  const phone = page.getByRole("article", { name: "Ana's simulated phone" });
  await expect(
    phone.getByRole("link", { name: "Open in its own window" }),
  ).toHaveAttribute(
    "href",
    "/simulator/users/15551230001?waba=1000000000000101",
  );
});

function withAutomation(): Snapshot {
  const state = structuredClone(snapshot);
  state.data.phone_settings["1000000000000201"]!.conversational_automation = {
    enable_welcome_message: false,
    prompts: ["Plan a trip", "Find a hotel"],
    commands: [
      { command_name: "tickets", command_description: "Book flight tickets" },
      { command_name: "hotel", command_description: "Book hotel" },
    ],
  };
  return state;
}

test("a new chat offers ice breakers and lists commands after a slash", async ({
  page,
}) => {
  await useSnapshot(page, withAutomation());
  const sent: unknown[] = [];
  await page.route(
    "**/_palomar/sessions/15551230001/messages",
    async (route) => {
      sent.push(route.request().postDataJSON());
      await route.fulfill({ status: 200, json: { data: {} } });
    },
  );
  await page.goto("/simulator");
  const phone = page.getByRole("article", { name: "Ana's simulated phone" });
  const breakers = phone.getByRole("group", { name: "Ice breakers" });
  await breakers.getByRole("button", { name: "Find a hotel" }).click();
  await expect
    .poll(() => sent)
    .toEqual([
      {
        phone_number_id: "1000000000000201",
        type: "text",
        text: { body: "Find a hotel" },
      },
    ]);
  const composer = phone.getByLabel("Message from Ana");
  await expect(composer).toHaveAttribute(
    "placeholder",
    "Type a message, or / for commands",
  );
  await composer.fill("/");
  const menu = phone.getByRole("group", { name: "Commands" });
  await expect(menu.getByRole("button")).toHaveCount(2);
  await composer.fill("/ho");
  await expect(menu.getByRole("button")).toHaveCount(1);
  await menu.getByRole("button", { name: /\/hotel/ }).click();
  await expect(composer).toHaveValue("/hotel ");
  await expect(composer).toBeFocused();
  await expect(menu).toHaveCount(0);
});

test("a link with pre-filled text dismisses the ice breakers", async ({
  page,
}) => {
  const state = withAutomation();
  const qr = {
    code: "QRCODE12345678",
    phone_number_id: "1000000000000201",
    prefilled_message: "Hello from this QR",
    deep_link_url: "https://wa.me/message/QRCODE12345678",
  };
  state.data.qr_codes[qr.code] = qr;
  await useSnapshot(page, state);
  await page.goto(`/simulator/users/15551230001?qr=${qr.code}&view=web`);
  await expect(
    page.getByLabel("Message from Ana", { exact: true }),
  ).toHaveValue(qr.prefilled_message);
  await expect(page.getByRole("group", { name: "Ice breakers" })).toHaveCount(
    0,
  );
});

test("portal saves a number's ice breakers and commands", async ({ page }) => {
  await useSnapshot(page, snapshot);
  let body: unknown = null;
  await page.route(
    "**/v26.0/1000000000000201/conversational_automation",
    async (route) => {
      expect(route.request().method()).toBe("POST");
      body = route.request().postDataJSON();
      await route.fulfill({ status: 200, json: { success: true } });
    },
  );
  await page.goto("/portal/wabas/1000000000000101/phones");
  await page.getByText("Ice breakers and commands (0 ice breakers").click();
  await page.getByLabel("Welcome message").check();
  await page.getByRole("button", { name: "Add ice breaker" }).click();
  await page.getByLabel("Ice breaker 1", { exact: true }).fill("Plan a trip");
  await page.getByRole("button", { name: "Add command" }).click();
  await page.getByLabel("Command 1 name").fill("/hotel");
  await page.getByLabel("Command 1 hint").fill("Book hotel");
  await page
    .getByRole("button", { name: "Save ice breakers and commands" })
    .click();
  await expect(
    page.getByText("Ice breakers and commands saved."),
  ).toBeVisible();
  expect(body).toEqual({
    enable_welcome_message: true,
    prompts: ["Plan a trip"],
    commands: [{ command_name: "hotel", command_description: "Book hotel" }],
  });
  await page.setViewportSize({ width: 390, height: 844 });
  expect(
    await page.evaluate(
      () => document.documentElement.scrollWidth <= window.innerWidth,
    ),
  ).toBe(true);
});

test("Flow preview links render a standalone form and report expired links", async ({
  page,
}) => {
  const token = "a".repeat(32);
  let expired = false;
  await page.route(
    "**/_palomar/flows/2000000000000001/preview?*",
    async (route) => {
      expect(new URL(route.request().url()).searchParams.get("token")).toBe(
        token,
      );
      await route.fulfill(
        expired
          ? {
              status: 400,
              json: {
                error: {
                  message:
                    "This preview link is invalid or has expired; request a new one with fields=preview.",
                },
              },
            }
          : {
              status: 200,
              json: {
                name: "Survey preview",
                asset: flowSample,
                expires_at: 1800000000,
              },
            },
      );
    },
  );
  const link = `/portal/flows/2000000000000001/preview?token=${token}`;
  await page.goto(link);
  await expect(
    page.getByRole("heading", { name: "Survey preview" }),
  ).toBeVisible();
  await expect(
    page.getByRole("link", { name: "User simulator", exact: true }),
  ).toHaveCount(0);
  await page.getByLabel("Your name").fill("Ana");
  await page.getByRole("button", { name: "Continue", exact: true }).click();
  await page.getByLabel("These details are correct").check();
  await page.getByRole("button", { name: "Submit", exact: true }).click();
  await expect(
    page.getByText("Flow completed.", { exact: true }),
  ).toBeVisible();
  await page.screenshot({
    path: "../local/flow-review-preview.png",
    fullPage: true,
  });
  expired = true;
  await page.reload();
  await expect(page.getByRole("alert")).toContainText("invalid or has expired");
  await expect(page.getByLabel("Your name")).toHaveCount(0);
});

test("a simulator call button keeps its message context after the UI refresh", async ({
  page,
}) => {
  const message: Message = {
    id: "wamid.call-button",
    phone_number_id: "1000000000000201",
    wa_id: "15551230001",
    direction: "outbound",
    body: "Call us",
    status: "delivered",
    timestamp: "1700000000",
    error: null,
    callback_data: null,
    reply_to: null,
    rich: {
      type: "interactive",
      data: {
        type: "voice_call",
        body: { text: "Call us" },
        action: {
          name: "voice_call",
          parameters: {
            display_text: "Call our team",
            ttl_minutes: 10080,
            payload: "support",
          },
        },
      },
    },
  };
  await useSnapshot(page, {
    ...snapshot,
    data: { ...snapshot.data, messages: [message] },
  });
  let sent: unknown;
  await page.route("**/_palomar/sessions/15551230001/calls", async (route) => {
    sent = route.request().postDataJSON();
    await route.fulfill({ status: 200, json: { data: { id: "call.test" } } });
  });
  await page.goto("/simulator");
  await page
    .getByRole("button", { name: "Call our team", exact: true })
    .click();
  await expect
    .poll(() => sent)
    .toEqual({ phone_number_id: "1000000000000201", message_id: message.id });
});

test("booking details open by keyboard with frozen text and safe links", async ({
  page,
}) => {
  const message: Message = {
    id: "wamid.booking",
    phone_number_id: "1000000000000201",
    wa_id: "15551230001",
    direction: "outbound",
    body: "Your appointment is confirmed.",
    status: "delivered",
    timestamp: "1700000000",
    error: null,
    callback_data: null,
    reply_to: null,
    template: {
      id: "booking",
      name: "appointment",
      language: "en_US",
      category: "UTILITY",
      header: "Appointment confirmed",
      footer: null,
      buttons: [
        {
          type: "booking_status",
          text: "View details",
          booking: {
            start_datetime: "2026-03-15T09:00:00-07:00",
            end_datetime: "2026-03-15T10:00:00-07:00",
            location: "123 Main St",
            notes: "Bring <passport> & arrive early.",
            phone_number: "+15551230000",
            email: "support@example.com",
            booking_url: "https://example.com/booking/ABC",
            booking_management_url: "javascript:alert(1)",
          },
        },
      ],
    },
  };
  await useSnapshot(page, {
    ...snapshot,
    data: { ...snapshot.data, messages: [message] },
  });
  const controls: string[] = [];
  page.on("request", (request) => {
    if (request.method() !== "GET") controls.push(request.url());
  });
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto("/simulator");
  const open = page.getByRole("button", { name: "View details", exact: true });
  await open.focus();
  await page.keyboard.press("Enter");
  const dialog = page.getByRole("dialog", { name: "Booking details" });
  await expect(dialog).toBeVisible();
  await expect(dialog).toContainText("2026-03-15T09:00:00-07:00");
  await expect(dialog).toContainText("123 Main St");
  await expect(dialog).toContainText("Bring <passport> & arrive early.");
  await expect(dialog.locator("passport, script")).toHaveCount(0);
  await expect(
    dialog.getByRole("link", { name: "Booking", exact: true }),
  ).toHaveAttribute("href", "https://example.com/booking/ABC");
  await expect(
    dialog.getByRole("link", { name: "Manage booking" }),
  ).toHaveCount(0);
  await page.screenshot({
    path: "../local/booking-details-mobile.png",
    fullPage: true,
  });
  await page.keyboard.press("Escape");
  await expect(dialog).toHaveCount(0);
  await expect(open).toBeFocused();
  expect(controls).toEqual([]);
});

test("webhook journal labels local scenario plans outside signed payloads", async ({
  page,
}) => {
  const hook: Webhook = {
    id: "webhook.scenario-example",
    waba_id: "1000000000000101",
    timestamp: "1700000000",
    status: "dropped",
    endpoint: "http://127.0.0.1:3000/webhook",
    headers: { "X-Hub-Signature-256": `sha256=${"0".repeat(64)}` },
    body: JSON.stringify({
      object: "whatsapp_business_account",
      entry: [
        {
          id: "1000000000000101",
          changes: [
            {
              field: "messages",
              value: {
                messaging_product: "whatsapp",
                metadata: {
                  display_phone_number: "+1 555-010-0001",
                  phone_number_id: "1000000000000201",
                },
                contacts: [{ profile: { name: "Ana" }, wa_id: "15551230001" }],
                messages: [
                  {
                    from: "15551230001",
                    id: "wamid.example",
                    timestamp: "1700000000",
                    type: "text",
                    text: { body: "Scenario example" },
                  },
                ],
              },
            },
          ],
        },
      ],
    }),
    total_attempts: 0,
    attempts: [],
    scenario: { seed: 42, sequence: 1, copies: 0, delay_ms: 25, dropped: true },
  };
  hook.headers["X-Hub-Signature-256"] =
    `sha256=${createHmac("sha256", "browser-fixture-secret").update(hook.body).digest("hex")}`;
  await useSnapshot(page, {
    ...snapshot,
    data: { ...snapshot.data, webhooks: [hook] },
  });
  await page.goto("/portal/wabas/1000000000000101/webhooks");
  const journal = page.locator(".webhook-panel");
  await expect(
    journal.getByText("Local scenario", { exact: false }),
  ).toBeVisible();
  const status = journal.getByRole("combobox", { name: /^Status/ });
  await status.focus();
  await status.selectOption("dropped");
  await expect(status).toBeFocused();
  await expect(journal.getByText("seed 42", { exact: false })).toBeVisible();
  await expect(
    journal.getByRole("button", { name: "Redeliver", exact: true }),
  ).toBeEnabled();
  await journal
    .getByLabel("Show the exact signed bytes", { exact: false })
    .check();
  const body = journal.getByLabel(`Body of ${hook.id}`);
  await expect(body).toHaveText(hook.body);
  await expect(body).not.toContainText("scenario");
  await page.setViewportSize({ width: 1200, height: 1000 });
  await journal.screenshot({
    path: test.info().outputPath("webhook-scenario-inspector.png"),
  });
});
