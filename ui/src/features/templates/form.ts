import type {
  HeaderFormat,
  ParameterFormat,
  Template,
  TemplateButton,
  TemplateComponent,
} from "../../lib/protocol";
import { exampleValues, templateVariables } from "./preview";
export interface Fields {
  name: string;
  language: string;
  category: "MARKETING" | "UTILITY";
  parameterFormat: ParameterFormat;
  headerFormat: HeaderFormat;
  header: string;
  // The Resumable Upload API handle a media header uses as its example.
  headerHandle: string;
  headerExample: string;
  body: string;
  bodyExamples: string;
  footer: string;
  buttons: TemplateButton[];
  // A call permission request or a limited-time offer, which Meta does not combine.
  special: "none" | "call_permission_request" | "limited_time_offer";
  offerText: string;
  offerExpires: boolean;
}
export const empty: Fields = {
  name: "",
  language: "en_US",
  category: "UTILITY",
  parameterFormat: "POSITIONAL",
  headerFormat: "TEXT",
  header: "",
  headerHandle: "",
  headerExample: "",
  body: "",
  bodyExamples: "",
  footer: "",
  buttons: [],
  special: "none",
  offerText: "",
  offerExpires: false,
};
export function fields(template?: Template): Fields {
  if (!template) return empty;
  const format = template.parameter_format;
  const header = template.components.find(
    (component) => component.type === "HEADER",
  );
  const body = template.components.find(
    (component) => component.type === "BODY",
  );
  const offer = template.components.find(
    (component) => component.type === "limited_time_offer",
  );
  const permission = template.components.some(
    (component) => component.type === "call_permission_request",
  );
  return {
    name: template.name,
    language: template.language,
    // The editor is not offered for authentication templates, whose text is preset.
    category: template.category === "MARKETING" ? "MARKETING" : "UTILITY",
    parameterFormat: format,
    headerFormat: header?.format ?? "TEXT",
    header: header?.text ?? "",
    headerHandle: header?.example?.header_handle?.[0] ?? "",
    headerExample: exampleValues(header, format)[0] ?? "",
    body: body?.text ?? "",
    bodyExamples: exampleValues(body, format).join("\n"),
    footer:
      template.components.find((component) => component.type === "FOOTER")
        ?.text ?? "",
    buttons: template.components.flatMap((component) =>
      component.type === "BUTTONS" ? component.buttons : [],
    ),
    special: offer
      ? "limited_time_offer"
      : permission
        ? "call_permission_request"
        : "none",
    offerText: offer?.limited_time_offer.text ?? "",
    offerExpires: offer?.limited_time_offer.has_expiration ?? false,
  };
}
// Named examples pair each line with the variable at the same position, in order
// of first appearance; Meta accepts them in any order.
function namedExamples(text: string, values: string[]) {
  return templateVariables(text, "NAMED").map((param_name, index) => ({
    param_name,
    example: values[index] ?? "",
  }));
}
export function templateComponents(
  value: Pick<
    Fields,
    | "parameterFormat"
    | "header"
    | "headerExample"
    | "body"
    | "bodyExamples"
    | "footer"
  > &
    Partial<
      Pick<
        Fields,
        | "buttons"
        | "headerFormat"
        | "headerHandle"
        | "special"
        | "offerText"
        | "offerExpires"
      >
    >,
  original?: TemplateComponent[],
): TemplateComponent[] {
  const named = value.parameterFormat === "NAMED";
  const components: TemplateComponent[] = [];
  const headerFormat = value.headerFormat ?? "TEXT";
  // Location headers take no example; a product header's product is chosen on send.
  if (headerFormat === "LOCATION" || headerFormat === "PRODUCT")
    components.push({ type: "HEADER", format: headerFormat });
  else if (headerFormat !== "TEXT") {
    if (value.headerHandle)
      components.push({
        type: "HEADER",
        format: headerFormat,
        example: { header_handle: [value.headerHandle] },
      });
  } else if (value.header)
    components.push({
      type: "HEADER",
      format: "TEXT",
      text: value.header,
      ...(value.headerExample
        ? {
            example: named
              ? {
                  header_text_named_params: namedExamples(value.header, [
                    value.headerExample,
                  ]),
                }
              : { header_text: [value.headerExample] },
          }
        : {}),
    });
  // Meta's limited-time offer example places the offer before the body.
  if (value.special === "limited_time_offer")
    components.push({
      type: "limited_time_offer",
      limited_time_offer: {
        text: value.offerText ?? "",
        ...(value.offerExpires ? { has_expiration: true } : {}),
      },
    });
  const lines = value.bodyExamples.split("\n");
  components.push({
    type: "BODY",
    text: value.body,
    ...(value.bodyExamples
      ? {
          example: named
            ? { body_text_named_params: namedExamples(value.body, lines) }
            : { body_text: [lines] },
        }
      : {}),
  });
  // Unchanged positional examples keep any additional rows saved earlier.
  const previousBody = original?.find((component) => component.type === "BODY");
  const body = components.find((component) => component.type === "BODY");
  if (
    !named &&
    body &&
    previousBody?.example?.body_text &&
    previousBody.text === value.body &&
    previousBody.example.body_text[0]?.join("\n") === value.bodyExamples
  )
    body.example = previousBody.example;
  // The editor has no card fields: editing a carousel template keeps its cards.
  const carousel = original?.find((component) => component.type === "CAROUSEL");
  if (carousel) components.push(carousel);
  if (value.footer) components.push({ type: "FOOTER", text: value.footer });
  if (value.buttons?.length)
    components.push({ type: "BUTTONS", buttons: value.buttons });
  if (value.special === "call_permission_request")
    components.push({ type: "call_permission_request" });
  return components;
}
