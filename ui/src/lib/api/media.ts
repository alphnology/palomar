import { request as fetch, readJson } from "./client";
export { checked } from "./client";
// Always use the local API/proxy path; never send a token to a URL supplied by metadata.
export function mediaDownloadPath(value: unknown, id: string): string {
  if (typeof value !== "string")
    throw new Error("The emulator returned an invalid download URL.");
  const url = new URL(value);
  if (
    url.pathname !== `/_media/${encodeURIComponent(id)}` ||
    !["http:", "https:"].includes(url.protocol)
  )
    throw new Error("The emulator returned an invalid download URL.");
  return url.pathname + url.search;
}

export async function fetchMediaBlob(
  id: string,
  token: string,
  signal?: AbortSignal,
): Promise<Blob> {
  const timeout = AbortSignal.timeout(30000);
  const request = {
    headers: { Authorization: `Bearer ${token}` },
    signal: signal ? AbortSignal.any([signal, timeout]) : timeout,
  };
  const metadata: unknown = await readJson(
    await fetch(`/v26.0/${encodeURIComponent(id)}`, request),
  );
  if (typeof metadata !== "object" || metadata === null || !("url" in metadata))
    throw new Error("The emulator returned invalid media metadata.");
  const response = await fetch(mediaDownloadPath(metadata.url, id), request);
  return response.blob();
}
