import type { Template } from "../../lib/protocol";

// Meta's preset authentication text, as its template preview example shows it for
// en_US and es_ES. Palomar uses the English text for other languages.
const PRESETS = {
  en: {
    code: (code: string) => `*${code}* is your verification code.`,
    security: "For your security, do not share this code.",
    expiry: (minutes: number) => `This code expires in ${minutes} minutes.`,
    copy: "Copy code",
  },
  es: {
    code: (code: string) => `Tu código de verificación es *${code}*.`,
    security: "Por tu seguridad, no lo compartas.",
    expiry: (minutes: number) => `Este código caduca en ${minutes} minutos.`,
    copy: "Copiar código",
  },
};

export function authenticationText(
  template: Template,
  code = "{{1}}",
): { body: string; footer?: string; button: string } | null {
  const spec = template.authentication;
  if (!spec) return null;
  const preset =
    template.language.split("_")[0] === "es" ? PRESETS.es : PRESETS.en;
  return {
    body: spec.add_security_recommendation
      ? `${preset.code(code)} ${preset.security}`
      : preset.code(code),
    footer:
      spec.code_expiration_minutes === undefined
        ? undefined
        : preset.expiry(spec.code_expiration_minutes),
    button: spec.button_text ?? preset.copy,
  };
}

// Meta requires the code twice: as the body parameter and the url button's parameter.
export function authenticationSendPayload(
  template: Template,
  to: string,
  code: string,
) {
  return {
    messaging_product: "whatsapp",
    recipient_type: "individual",
    to,
    type: "template",
    template: {
      name: template.name,
      language: { code: template.language },
      components: [
        { type: "body", parameters: [{ type: "text", text: code }] },
        {
          type: "button",
          sub_type: "url",
          index: "0",
          parameters: [{ type: "text", text: code }],
        },
      ],
    },
  };
}
