// Render only the source placeholders; parameter values remain literal text.
export function templatePreview(text: string, examples: string[]): string {
  return text.replace(
    /\{\{([1-9][0-9]*)\}\}/g,
    (placeholder: string, number: string) =>
      examples[Number(number) - 1] || placeholder,
  );
}
