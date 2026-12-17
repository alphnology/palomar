import { Fragment, type ReactNode } from "react";

// WhatsApp's inline styles: the markers hug the text they wrap and stand at
// word edges, so snake_case and 2*3*4 stay as typed.
const INLINE =
  /(?<![\p{L}\p{N}])(\*[^\s*](?:[^*\n]*[^\s*])?\*|_[^\s_](?:[^_\n]*[^\s_])?_|~[^\s~](?:[^~\n]*[^\s~])?~|`[^`\n]+`)(?![\p{L}\p{N}])/u;
const BULLET = /^[-*] /;
const NUMBERED = /^(\d{1,3})\. /;
const QUOTE = /^> /;
// WhatsApp turns web addresses into links; trailing punctuation stays text.
const URL_PATTERN = /(https?:\/\/[^\s<>"]+[^\s<>".,;:!?)\]'])/;

function links(text: string, key: number): ReactNode {
  const parts = text.split(URL_PATTERN);
  if (parts.length === 1) return text;
  return (
    <Fragment key={key}>
      {parts.map((part, index) =>
        index % 2 === 0 ? (
          part
        ) : (
          <a key={index} href={part} target="_blank" rel="noreferrer noopener">
            {part}
          </a>
        ),
      )}
    </Fragment>
  );
}

function inline(text: string): ReactNode[] {
  return text.split(INLINE).map((part, index) => {
    if (index % 2 === 0) return links(part, index);
    const inner = part.slice(1, -1);
    switch (part[0]) {
      case "*":
        return <strong key={index}>{inner}</strong>;
      case "_":
        return <em key={index}>{inner}</em>;
      case "~":
        return <s key={index}>{inner}</s>;
      default:
        return <code key={index}>{inner}</code>;
    }
  });
}

type Block =
  | { kind: "text"; lines: string[] }
  | { kind: "bullets"; lines: string[] }
  | { kind: "numbered"; lines: string[]; start: number }
  | { kind: "quote"; lines: string[] };

function blocks(text: string): Block[] {
  const result: Block[] = [];
  for (const line of text.split("\n")) {
    const number = NUMBERED.exec(line);
    const kind = BULLET.test(line)
      ? "bullets"
      : number
        ? "numbered"
        : QUOTE.test(line)
          ? "quote"
          : "text";
    const content =
      kind === "text" ? line : line.slice(number ? number[0].length : 2);
    const previous = result.at(-1);
    if (previous?.kind === kind) previous.lines.push(content);
    else if (kind === "numbered")
      result.push({ kind, lines: [content], start: Number(number![1]) });
    else result.push({ kind, lines: [content] });
  }
  return result;
}

/**
 * A message body with WhatsApp's formatting: bullets, numbered lists, quotes, bold,
 * italic, strike, code and links.
 */
export function WhatsAppText({ text }: { text: string }) {
  return (
    <div className="wa-text">
      {blocks(text).map((block, index) =>
        block.kind === "bullets" ? (
          <ul key={index}>
            {block.lines.map((line, row) => (
              <li key={row}>{inline(line)}</li>
            ))}
          </ul>
        ) : block.kind === "numbered" ? (
          <ol key={index} start={block.start}>
            {block.lines.map((line, row) => (
              <li key={row}>{inline(line)}</li>
            ))}
          </ol>
        ) : block.kind === "quote" ? (
          <blockquote key={index}>
            {block.lines.map((line, row) => (
              <Fragment key={row}>
                {row > 0 && "\n"}
                {inline(line)}
              </Fragment>
            ))}
          </blockquote>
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
