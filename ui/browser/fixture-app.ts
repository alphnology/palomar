import { expect, type Page } from "@playwright/test";
import { readFile } from "node:fs/promises";
import { resolve, sep } from "node:path";
import { snapshot } from "../src/test/fixtures.ts";
import type { Snapshot } from "../src/protocol.ts";

export async function useSnapshot(page: Page, state: Snapshot) {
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

export async function preparePage(page: Page) {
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
}
