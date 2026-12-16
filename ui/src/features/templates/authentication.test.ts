import { describe, expect, it } from "vitest";
import type { Template } from "../../lib/protocol";
import {
  authenticationSendPayload,
  authenticationText,
} from "./authentication";

const template: Template = {
  waba_id: "1000000000000101",
  id: "2000000000000020",
  name: "verification_code",
  language: "en_US",
  category: "AUTHENTICATION",
  parameter_format: "POSITIONAL",
  status: "APPROVED",
  components: [],
  rejected_reason: null,
  authentication: {
    add_security_recommendation: true,
    code_expiration_minutes: 5,
  },
};

describe("authentication templates", () => {
  it("preview Meta's preset text with the code in place", () => {
    expect(authenticationText(template, "4821")).toEqual({
      body: "*4821* is your verification code. For your security, do not share this code.",
      footer: "This code expires in 5 minutes.",
      button: "Copy code",
    });
    expect(
      authenticationText({
        ...template,
        language: "es_MX",
        authentication: {
          add_security_recommendation: false,
          button_text: "Copiar",
        },
      }),
    ).toEqual({
      body: "Tu código de verificación es *{{1}}*.",
      footer: undefined,
      button: "Copiar",
    });
    expect(
      authenticationText({ ...template, authentication: undefined }),
    ).toBeNull();
  });

  it("send the code as the body and url button parameters", () => {
    const payload = authenticationSendPayload(template, "15551230001", "4821");
    expect(payload.template.components).toEqual([
      { type: "body", parameters: [{ type: "text", text: "4821" }] },
      {
        type: "button",
        sub_type: "url",
        index: "0",
        parameters: [{ type: "text", text: "4821" }],
      },
    ]);
  });
});
