import type { BotCommand } from "../../protocol";

/**
 * The commands to list while the user types a command name: the draft starts with
 * "/" and has no space yet, as WhatsApp lists commands after a forward slash.
 */
export function matchingCommands(
  commands: BotCommand[],
  draft: string,
): BotCommand[] {
  if (!draft.startsWith("/") || /\s/.test(draft)) return [];
  const typed = draft.slice(1).toLowerCase();
  return commands.filter((command) =>
    command.command_name.toLowerCase().startsWith(typed),
  );
}

/** Tappable ice breakers shown in a chat that has no messages yet. */
export function IceBreakers({
  prompts,
  disabled,
  send,
}: {
  prompts: string[];
  disabled: boolean;
  send: (text: string) => void;
}) {
  if (prompts.length === 0) return null;
  return (
    <div className="ice-breakers" role="group" aria-label="Ice breakers">
      {prompts.map((prompt, index) => (
        <button
          type="button"
          key={`${index}:${prompt}`}
          disabled={disabled}
          onClick={() => send(prompt)}
        >
          {prompt}
        </button>
      ))}
    </div>
  );
}

/** The command list above the composer; choosing one fills in its name. */
export function CommandMenu({
  commands,
  draft,
  choose,
}: {
  commands: BotCommand[];
  draft: string;
  choose: (command: BotCommand) => void;
}) {
  const listed = matchingCommands(commands, draft);
  if (listed.length === 0) return null;
  return (
    <div className="command-menu" role="group" aria-label="Commands">
      {listed.map((command) => (
        <button
          type="button"
          key={command.command_name}
          onClick={() => choose(command)}
        >
          <strong>/{command.command_name}</strong>
          <small>{command.command_description}</small>
        </button>
      ))}
    </div>
  );
}
