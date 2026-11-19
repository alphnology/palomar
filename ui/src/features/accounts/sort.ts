/** Names compare as people read them: "Seed 2" before "Seed 10", ignoring case. */
const collator = new Intl.Collator(undefined, {
  numeric: true,
  sensitivity: "base",
});
export function byName(a: string, b: string): number {
  return collator.compare(a, b);
}
