// Independent endpoint crypto based on Meta's public Flow wire contract.
// Invoked by the loopback HTTP receiver, with one bounded envelope on stdin.
import { readFileSync } from "node:fs";
import {
  privateDecrypt,
  createDecipheriv,
  createCipheriv,
  constants,
} from "node:crypto";
const fixture = JSON.parse(
  readFileSync(
    new URL("../../tests/fixtures/flow-crypto.json", import.meta.url),
    "utf8",
  ),
);
let raw = "";
for await (const chunk of process.stdin) {
  raw += chunk;
  if (raw.length > 32768) throw new Error("Envelope exceeds test limit");
}
const envelope = JSON.parse(raw);
const key = privateDecrypt(
  {
    key: fixture.private_key,
    padding: constants.RSA_PKCS1_OAEP_PADDING,
    oaepHash: "sha256",
  },
  Buffer.from(envelope.encrypted_aes_key, "base64"),
);
const iv = Buffer.from(envelope.initial_vector, "base64"),
  bytes = Buffer.from(envelope.encrypted_flow_data, "base64");
if (key.length !== 16 || iv.length !== 16)
  throw new Error("Invalid key/nonce size");
const decipher = createDecipheriv("aes-128-gcm", key, iv);
decipher.setAuthTag(bytes.subarray(-16));
const request = JSON.parse(
  Buffer.concat([decipher.update(bytes.subarray(0, -16)), decipher.final()]),
);
let response;
if (request.flow_token === "sdk-form-token") {
  if (request.action === "INIT" || request.action === "BACK")
    response = { screen: "DETAILS", data: { name: "" } };
  else if (request.screen === "DETAILS")
    response = {
      screen: "CONFIRM",
      data: { name: request.data.name, summary: `Hello ${request.data.name}` },
    };
  else if (request.screen === "CONFIRM")
    response = {
      screen: "SUCCESS",
      data: {
        extension_message_response: {
          params: { flow_token: request.flow_token, name: request.data.name },
        },
      },
    };
  else throw new Error("Unexpected screen");
} else
  response =
    request.action === "ping"
      ? { data: { status: "active" } }
      : { screen: "WELCOME", data: { name: request.data?.name ?? "unknown" } };

const cipher = createCipheriv(
  "aes-128-gcm",
  key,
  iv.map((b) => b ^ 255),
);
const encrypted = Buffer.concat([
  cipher.update(JSON.stringify(response)),
  cipher.final(),
  cipher.getAuthTag(),
]).toString("base64");
process.stdout.write(JSON.stringify({ request, response: encrypted }));
