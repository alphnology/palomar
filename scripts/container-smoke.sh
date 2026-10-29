#!/bin/sh
# Verify an already built image through its public HTTP surface, then remove it.
set -eu
image=${1:-palomar:local}
container=$(docker run --detach --publish 127.0.0.1::4590 "$image")
trap 'docker rm --force "$container" >/dev/null' EXIT HUP INT TERM
address=$(docker port "$container" 4590/tcp)
node --input-type=module - "$address" <<'JS'
const base = `http://${process.argv[2]}`;
for (let attempt = 0; attempt < 50; attempt++) {
  try {
    const response = await fetch(`${base}/_emulator/health`, { signal: AbortSignal.timeout(1000) });
    if (response.ok && (await response.json()).service === "palomar") break;
  } catch { /* Wait for the process to bind its listener. */ }
  if (attempt === 49) throw new Error("Container did not become healthy.");
  await new Promise((resolve) => setTimeout(resolve, 100));
}
const portal = await fetch(`${base}/portal`);
if (!portal.ok || !(await portal.text()).includes('id="root"')) throw new Error("Embedded UI missing.");
const state = await fetch(`${base}/v26.0/1000000000000201`, { headers: { Authorization: "Bearer EMULATOR_TOKEN" } });
if (!state.ok || (await state.json()).id !== "1000000000000201") throw new Error("Graph seed read failed.");
async function json(path, method = "GET", body, token = "EMULATOR_TOKEN") {
  const response = await fetch(`${base}${path}`, {
    method,
    headers: { "Content-Type": "application/json", Authorization: `Bearer ${token}` },
    ...(body === undefined ? {} : { body: JSON.stringify(body) }),
    signal: AbortSignal.timeout(5000),
  });
  const value = await response.json();
  if (!response.ok) throw new Error(`Smoke request failed: ${method} ${path} (${response.status})`);
  return value;
}
const business = (await json("/_emulator/businesses", "POST", { name: "Container business" })).data;
const waba = (await json("/_emulator/wabas", "POST", { name: "Container WABA", business_id: business.id })).data;
const owned = await json(`/v26.0/${business.id}/owned_whatsapp_business_accounts`);
if (owned.data.length !== 1 || owned.data[0].id !== waba.id) throw new Error("Business ownership edge failed.");
await json("/_emulator/settings", "PUT", { auth_mode: "strict" });
const issued = await json("/_emulator/credentials", "POST", { name: "Container client", waba_id: waba.id, access: "read_only" });
if ((await json(`/v26.0/${waba.id}`, "GET", undefined, issued.access_token)).id !== waba.id) throw new Error("Scoped read failed.");
async function denied(path, method, token, status) {
  const response = await fetch(`${base}${path}`, { method, headers: { Authorization: `Bearer ${token}` }, signal: AbortSignal.timeout(5000) });
  const value = await response.json();
  if (response.status !== status || value.error?.code !== (status === 401 ? 190 : 200)) throw new Error("Scoped access denial failed.");
}
await denied("/v26.0/1000000000000101", "GET", issued.access_token, 403);
await denied(`/v26.0/${waba.id}/subscribed_apps`, "POST", issued.access_token, 403);
const metadata = JSON.stringify(await json("/_emulator/credentials"));
if (metadata.includes(issued.access_token) || metadata.includes("access_token")) throw new Error("Credential metadata leaked a token.");
await json(`/_emulator/credentials/${issued.data.id}`, "DELETE");
await denied(`/v26.0/${waba.id}`, "GET", issued.access_token, 401);
await json(`/_emulator/wabas/${waba.id}`, "DELETE");
await json(`/_emulator/businesses/${business.id}`, "DELETE");
console.log("Container health, UI, Graph, business ownership, scoped permissions, and revocation passed.");
JS
