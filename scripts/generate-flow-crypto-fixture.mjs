// Independent Node/OpenSSL producer for the Rust Flow crypto contract.
// Fixture keys are TEST ONLY. Regeneration intentionally changes RSA-OAEP ciphertext.
// Wire algorithm: Meta's WhatsApp-Flows-Tools/examples/endpoint/go/flows-endpoint/main.go.
import {
  generateKeyPairSync,
  randomBytes,
  publicEncrypt,
  createCipheriv,
  constants,
} from "node:crypto";
import { writeFileSync } from "node:fs";
const { publicKey, privateKey } = generateKeyPairSync("rsa", {
  modulusLength: 2048,
  publicKeyEncoding: { type: "spki", format: "pem" },
  privateKeyEncoding: { type: "pkcs8", format: "pem" },
});
const key = randomBytes(16),
  iv = randomBytes(16);
const request = {
  version: "3.0",
  action: "INIT",
  flow_token: "fixture-token",
  data: { name: "Ana" },
};
const response = { screen: "WELCOME", data: { greeting: "Hello Ana" } };
function seal(value, nonce) {
  const cipher = createCipheriv("aes-128-gcm", key, nonce);
  return Buffer.concat([
    cipher.update(JSON.stringify(value)),
    cipher.final(),
    cipher.getAuthTag(),
  ]).toString("base64");
}
const other = generateKeyPairSync("rsa", {
  modulusLength: 2048,
  publicKeyEncoding: { type: "spki", format: "pem" },
  privateKeyEncoding: { type: "pkcs8", format: "pem" },
});
const fixture = {
  other_public_key: other.publicKey,
  producer: "Node node:crypto / OpenSSL; test key only",
  public_key: publicKey,
  private_key: privateKey,
  aes_key: key.toString("base64"),
  iv: iv.toString("base64"),
  request,
  response,
  envelope: {
    encrypted_aes_key: publicEncrypt(
      {
        key: publicKey,
        padding: constants.RSA_PKCS1_OAEP_PADDING,
        oaepHash: "sha256",
      },
      key,
    ).toString("base64"),
    initial_vector: iv.toString("base64"),
    encrypted_flow_data: seal(request, iv),
  },
  encrypted_response: seal(
    response,
    iv.map((b) => b ^ 255),
  ),
};
writeFileSync(
  new URL("../tests/fixtures/flow-crypto.json", import.meta.url),
  JSON.stringify(fixture, null, 2) + "\n",
);
