import type { Template, TemplateComponent } from "../../lib/protocol";
export interface Fields {
  name: string;
  language: string;
  category: "MARKETING" | "UTILITY";
  header: string;
  headerExample: string;
  body: string;
  bodyExamples: string;
  footer: string;
}
export const empty: Fields = {
  name: "",
  language: "en_US",
  category: "UTILITY",
  header: "",
  headerExample: "",
  body: "",
  bodyExamples: "",
  footer: "",
};
export function fields(template?: Template): Fields {
  if (!template) return empty;
  const header = template.components.find(
    (component) => component.type === "HEADER",
  );
  const body = template.components.find(
    (component) => component.type === "BODY",
  );
  return {
    name: template.name,
    language: template.language,
    category: template.category,
    header: header?.text ?? "",
    headerExample: header?.example?.header_text[0] ?? "",
    body: body?.text ?? "",
    bodyExamples: body?.example?.body_text[0]?.join("\n") ?? "",
    footer:
      template.components.find((component) => component.type === "FOOTER")
        ?.text ?? "",
  };
}
export function templateComponents(
  value: Pick<
    Fields,
    "header" | "headerExample" | "body" | "bodyExamples" | "footer"
  >,
  original?: TemplateComponent[],
): TemplateComponent[] {
  const components: TemplateComponent[] = [];
  if (value.header)
    components.push({
      type: "HEADER",
      format: "TEXT",
      text: value.header,
      ...(value.headerExample
        ? { example: { header_text: [value.headerExample] } }
        : {}),
    });
  components.push({
    type: "BODY",
    text: value.body,
    ...(value.bodyExamples
      ? { example: { body_text: [value.bodyExamples.split("\n")] } }
      : {}),
  });
  const previousBody = original?.find((component) => component.type === "BODY");
  const body = components.find((component) => component.type === "BODY");
  if (
    body &&
    previousBody?.example &&
    previousBody.text === value.body &&
    previousBody.example.body_text[0]?.join("\n") === value.bodyExamples
  )
    body.example = previousBody.example;
  if (value.footer) components.push({ type: "FOOTER", text: value.footer });
  return components;
}
