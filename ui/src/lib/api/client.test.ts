import { afterEach, expect, it, vi } from "vitest";
import { checked, controlRequest, readJson, request } from "./client";
afterEach(() => vi.unstubAllGlobals());
it("prefers actionable Graph details and safely handles non-JSON failures", async () => {
  await expect(
    checked(
      Response.json(
        {
          error: {
            message: "Generic",
            error_data: { details: "Choose an owning WABA." },
          },
        },
        { status: 400 },
      ),
    ),
  ).rejects.toThrow("Generic: Choose an owning WABA.");
  await expect(
    checked(new Response("<html>secret proxy page</html>", { status: 502 })),
  ).rejects.toThrow("The emulator rejected this request (HTTP 502).");
  await expect(
    checked(
      Response.json(
        { error: { message: "Missing permission" } },
        { status: 403 },
      ),
    ),
  ).rejects.toThrow("Missing permission");
});
it("keeps the Graph code and title alongside details", async () => {
  await expect(
    checked(
      Response.json(
        {
          error: {
            message: "(#131026) Message undeliverable",
            code: 131026,
            error_data: { details: "Unable to deliver message." },
          },
        },
        { status: 400 },
      ),
    ),
  ).rejects.toThrow(
    "(#131026) Message undeliverable: Unable to deliver message.",
  );
});
it("handles empty successes and sanitizes invalid JSON", async () => {
  expect(await readJson(new Response(null, { status: 204 }))).toBeNull();
  expect(await readJson(new Response(""))).toBeNull();
  await expect(
    readJson(new Response("<html>private data</html>")),
  ).rejects.toThrow("The emulator returned an invalid JSON response.");
});
it("preserves JSON and multipart encoding and composes caller cancellation", async () => {
  const fetch = vi.fn().mockResolvedValue(new Response(null, { status: 204 }));
  vi.stubGlobal("fetch", fetch);
  await controlRequest("/_emulator/settings", "PATCH", {
    enforce_window: true,
  });
  expect(fetch.mock.calls[0]?.[1]).toMatchObject({
    method: "PATCH",
    body: '{"enforce_window":true}',
    headers: { "Content-Type": "application/json" },
  });
  const controller = new AbortController();
  const body = new FormData();
  body.append("file", new Blob(["hi"]), "sample.txt");
  await request("/v26.0/phone/media", {
    method: "POST",
    body,
    signal: controller.signal,
  });
  const init = fetch.mock.calls[1]?.[1] as RequestInit;
  expect(init.body).toBe(body);
  expect(init.headers).toBeUndefined();
  controller.abort();
  expect(init.signal?.aborted).toBe(true);
  await expect(request("//evil.test/path")).rejects.toThrow("local API path");
  await expect(request("/\\evil.test/path")).rejects.toThrow("local API path");
  await expect(request("/\n/evil.test/path")).rejects.toThrow("local API path");
  expect(fetch).toHaveBeenCalledTimes(2);
});
