import { expect, it } from "vitest";
import { credentialList, issuedCredential } from "./credentials";
const metadata = {
  id: "1",
  name: "SDK",
  waba_id: "1000000000000101",
  access: "read_only",
};
it("validates redacted metadata separately from the one-time issuance response", () => {
  expect(credentialList({ data: [metadata] })).toEqual([metadata]);
  expect(() => issuedCredential({ data: metadata })).toThrow();
  const token = "palomar_scoped_" + "a".repeat(64);
  expect(
    issuedCredential({ data: metadata, access_token: token }).access_token,
  ).toBe(token);
});
it("rejects unsupported permissions and malformed secrets without echoing them", () => {
  expect(() =>
    credentialList({ data: [{ ...metadata, access: "admin" }] }),
  ).toThrow();
  for (const token of ["private-invalid-secret", "palomar_scoped_x", 42]) {
    expect(() =>
      issuedCredential({ data: metadata, access_token: token }),
    ).toThrow("Invalid credential issuance response.");
  }
});
