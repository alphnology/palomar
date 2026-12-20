import { Fragment, type ReactNode } from "react";
const TOKEN =
  /(```[^`]+```|\[[^\]\n]+\]\([^\s)]+\)|\*[^*\n]+\*|_[^_\n]+_|~[^~\n]+~)/g;
function inline(text: string): ReactNode[] {
  return text.split(TOKEN).map((part, index) => {
    if (index % 2 === 0) return part;
    if (part.startsWith("```"))
      return <code key={index}>{part.slice(3, -3)}</code>;
    if (part.startsWith("[")) {
      const match = /^\[([^\]]+)\]\(([^)]+)\)$/.exec(part);
      if (match) {
        try {
          const url = new URL(match[2]!);
          if (["http:", "https:"].includes(url.protocol))
            return (
              <a
                key={index}
                href={url.href}
                target="_blank"
                rel="noopener noreferrer"
              >
                {match[1]}
              </a>
            );
        } catch {
          /* Leave invalid links as escaped text. */
        }
      }
      return part;
    }
    const content = part.slice(1, -1);
    return part[0] === "*" ? (
      <strong key={index}>{content}</strong>
    ) : part[0] === "_" ? (
      <em key={index}>{content}</em>
    ) : (
      <s key={index}>{content}</s>
    );
  });
}
/** Only documented notes formatting; all content stays React text, never HTML. */
export function BookingNotes({ text }: { text: string }) {
  const blocks: { list: boolean; lines: string[] }[] = [];
  for (const line of text.split("\n")) {
    const list = line.startsWith("- ");
    const prior = blocks.at(-1);
    if (prior?.list === list) prior.lines.push(list ? line.slice(2) : line);
    else blocks.push({ list, lines: [list ? line.slice(2) : line] });
  }
  return (
    <div className="booking-notes" style={{ whiteSpace: "pre-wrap" }}>
      {blocks.map((block, index) =>
        block.list ? (
          <ul key={index}>
            {block.lines.map((line, row) => (
              <li key={row}>{inline(line)}</li>
            ))}
          </ul>
        ) : (
          <p key={index}>
            {block.lines.map((line, row) => (
              <Fragment key={row}>
                {row > 0 && "\n"}
                {inline(line)}
              </Fragment>
            ))}
          </p>
        ),
      )}
    </div>
  );
}
