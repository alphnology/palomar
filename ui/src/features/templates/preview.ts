import type {
  NamedExample,
  ParameterFormat,
  TemplateComponent,
} from "../../lib/protocol";

const placeholders: Record<ParameterFormat, RegExp> = {
  POSITIONAL: /\{\{([1-9][0-9]*)\}\}/g,
  NAMED: /\{\{([a-z_]+)\}\}/g,
};
// Variables in the order values are supplied: positional numbers ascending,
// named variables by first appearance.
export function templateVariables(
  text: string,
  format: ParameterFormat = "POSITIONAL",
): string[] {
  const tokens = [
    ...new Set([...text.matchAll(placeholders[format])].map((m) => m[1] ?? "")),
  ];
  return format === "NAMED"
    ? tokens
    : tokens.sort((a, b) => Number(a) - Number(b));
}
// Render only the source placeholders; parameter values remain literal text.
export function templatePreview(
  text: string,
  values: string[],
  format: ParameterFormat = "POSITIONAL",
): string {
  const variables = templateVariables(text, format);
  return text.replace(
    placeholders[format],
    (placeholder: string, token: string) =>
      values[
        format === "NAMED" ? variables.indexOf(token) : Number(token) - 1
      ] || placeholder,
  );
}
function named(examples: NamedExample[], variables: string[]): string[] {
  return variables.map(
    (name) =>
      examples.find((example) => example.param_name === name)?.example ?? "",
  );
}
// The first example row in variable order, whichever format stored it.
export function exampleValues(
  component: TemplateComponent | undefined,
  format: ParameterFormat,
): string[] {
  if (component?.type === "HEADER")
    return (
      component.example?.header_text ??
      named(
        component.example?.header_text_named_params ?? [],
        templateVariables(component.text ?? "", format),
      )
    );
  if (component?.type === "BODY")
    return (
      component.example?.body_text?.[0] ??
      named(
        component.example?.body_text_named_params ?? [],
        templateVariables(component.text, format),
      )
    );
  return [];
}
