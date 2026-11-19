import { Button } from "../../components/ui/Primitives";
import { Form } from "../../components/ui/Form";
import { useState } from "react";
import type { FormEvent } from "react";
import type { BotCommand, ConversationalAutomation } from "../../protocol";

// Meta's documented limits for conversational components.
export const MAX_PROMPTS = 4;
export const MAX_PROMPT_CHARS = 80;
export const MAX_COMMANDS = 30;
export const MAX_COMMAND_NAME_CHARS = 32;
export const MAX_COMMAND_DESCRIPTION_CHARS = 256;

/** The request body that saves a draft: every part, so the number matches the form. */
export function automationRequest(
  draft: ConversationalAutomation,
): ConversationalAutomation {
  return {
    enable_welcome_message: draft.enable_welcome_message,
    prompts: draft.prompts.map((prompt) => prompt.trim()).filter(Boolean),
    commands: draft.commands
      .map((command) => ({
        command_name: command.command_name.trim().replace(/^\/+/, ""),
        command_description: command.command_description.trim(),
      }))
      .filter((command) => command.command_name || command.command_description),
  };
}

export function AutomationEditor({
  automation,
  disabled,
  save,
}: {
  automation: ConversationalAutomation;
  disabled: boolean;
  save: (body: ConversationalAutomation) => Promise<boolean>;
}) {
  const [draft, setDraft] = useState<ConversationalAutomation | null>(null);
  const current = draft ?? automation;
  const edit = (patch: Partial<ConversationalAutomation>) =>
    setDraft({ ...current, ...patch });
  const setPrompt = (index: number, text: string) =>
    edit({
      prompts: current.prompts.map((prompt, at) =>
        at === index ? text : prompt,
      ),
    });
  const setCommand = (index: number, patch: Partial<BotCommand>) =>
    edit({
      commands: current.commands.map((command, at) =>
        at === index ? { ...command, ...patch } : command,
      ),
    });
  async function submit(event: FormEvent) {
    event.preventDefault();
    if (await save(automationRequest(current))) setDraft(null);
  }
  const summary = [
    `${automation.prompts.length} ${automation.prompts.length === 1 ? "ice breaker" : "ice breakers"}`,
    `${automation.commands.length} ${automation.commands.length === 1 ? "command" : "commands"}`,
  ].join(", ");
  return (
    <details className="disclosure automation-editor">
      <summary>Ice breakers and commands ({summary})</summary>
      <p className="muted">
        Users see these when they open a chat with this number in the simulator.
        Tapping one sends its text as a normal message.
      </p>
      <Form onSubmit={(event) => void submit(event)}>
        <label className="checkbox-label">
          <input
            type="checkbox"
            checked={current.enable_welcome_message}
            onChange={(event) =>
              edit({ enable_welcome_message: event.target.checked })
            }
            disabled={disabled}
          />
          Welcome message
        </label>
        <small className="field-hint">
          Palomar saves this setting but sends no webhook for it, because
          Meta&apos;s docs don&apos;t describe one.
        </small>
        <fieldset className="automation-list">
          <legend>
            Ice breakers ({current.prompts.length} of {MAX_PROMPTS})
          </legend>
          {current.prompts.map((prompt, index) => (
            <div className="automation-row" key={index}>
              <input
                aria-label={`Ice breaker ${index + 1}`}
                maxLength={MAX_PROMPT_CHARS}
                value={prompt}
                placeholder="Plan a trip"
                onChange={(event) => setPrompt(index, event.target.value)}
                disabled={disabled}
              />
              <Button
                type="button"
                aria-label={`Remove ice breaker ${index + 1}`}
                disabled={disabled}
                onClick={() =>
                  edit({
                    prompts: current.prompts.filter((_, at) => at !== index),
                  })
                }
              >
                Remove
              </Button>
            </div>
          ))}
          <Button
            type="button"
            disabled={disabled || current.prompts.length >= MAX_PROMPTS}
            onClick={() => edit({ prompts: [...current.prompts, ""] })}
          >
            Add ice breaker
          </Button>
          <small className="field-hint">
            Up to {MAX_PROMPTS}, {MAX_PROMPT_CHARS} characters each. No emojis.
          </small>
        </fieldset>
        <fieldset className="automation-list">
          <legend>
            Commands ({current.commands.length} of {MAX_COMMANDS})
          </legend>
          {current.commands.map((command, index) => (
            <div className="automation-row" key={index}>
              <input
                aria-label={`Command ${index + 1} name`}
                required
                maxLength={MAX_COMMAND_NAME_CHARS}
                value={command.command_name}
                placeholder="tickets"
                onChange={(event) =>
                  setCommand(index, { command_name: event.target.value })
                }
                disabled={disabled}
              />
              <input
                aria-label={`Command ${index + 1} hint`}
                required
                maxLength={MAX_COMMAND_DESCRIPTION_CHARS}
                value={command.command_description}
                placeholder="Book flight tickets"
                onChange={(event) =>
                  setCommand(index, {
                    command_description: event.target.value,
                  })
                }
                disabled={disabled}
              />
              <Button
                type="button"
                aria-label={`Remove command ${index + 1}`}
                disabled={disabled}
                onClick={() =>
                  edit({
                    commands: current.commands.filter((_, at) => at !== index),
                  })
                }
              >
                Remove
              </Button>
            </div>
          ))}
          <Button
            type="button"
            disabled={disabled || current.commands.length >= MAX_COMMANDS}
            onClick={() =>
              edit({
                commands: [
                  ...current.commands,
                  { command_name: "", command_description: "" },
                ],
              })
            }
          >
            Add command
          </Button>
          <small className="field-hint">
            Users see commands when they type /. Names have up to{" "}
            {MAX_COMMAND_NAME_CHARS} characters and no slash; hints up to{" "}
            {MAX_COMMAND_DESCRIPTION_CHARS}. No emojis.
          </small>
        </fieldset>
        <div className="phone-actions">
          <Button variant="primary" disabled={disabled || !draft}>
            Save ice breakers and commands
          </Button>
          <Button
            type="button"
            disabled={disabled || !draft}
            onClick={() => setDraft(null)}
          >
            Discard edits
          </Button>
        </div>
      </Form>
    </details>
  );
}
