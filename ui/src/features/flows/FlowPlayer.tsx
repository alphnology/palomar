import { Button } from "../../components/ui/Primitives";
import { useState } from "react";
import type { FlowDefinition, FlowNode } from "../../lib/protocol/flows";
import {
  advance,
  answerLimit,
  fields,
  initialForm,
  isInput,
  label,
  options,
} from "./runtime";
import type { FlowStep, Values } from "./runtime";
import { Form } from "../../components/ui/Form";
interface Frame {
  screen: string;
  data: Values;
  form: Values;
}
type Props = {
  definition: FlowDefinition;
  start: string;
  data?: Values;
  disabled?: boolean;
  complete: (steps: FlowStep[], response: Values) => Promise<boolean> | boolean;
};
export function FlowPlayer(props: Props) {
  try {
    const screen = props.definition.screens.find((s) => s.id === props.start);
    if (!screen) throw new Error("Flow screen is unavailable.");
    initialForm(screen, props.data ?? {});
  } catch (error) {
    return (
      <p className="notice error" role="alert">
        {error instanceof Error
          ? error.message
          : "This Flow cannot be rendered."}
      </p>
    );
  }
  return <Player {...props} />;
}
function Player({
  definition,
  start,
  data = {},
  disabled = false,
  complete,
}: Props) {
  const makeFrame = (id: string, data: Values): Frame => {
    const screen = definition.screens.find((s) => s.id === id);
    if (!screen) throw new Error("Flow screen is unavailable.");
    return { screen: id, data, form: initialForm(screen, data) };
  };
  const [frames, setFrames] = useState<Frame[]>(() => [makeFrame(start, data)]);
  const [error, setError] = useState<string | null>(null);
  const [pending, setPending] = useState(false);
  const [result, setResult] = useState<Values | null>(null);
  const frame = frames.at(-1)!;
  const screen = definition.screens.find((s) => s.id === frame.screen)!;
  const update = (name: string, value: unknown) =>
    setFrames((prior) =>
      prior.map((f, i) =>
        i === prior.length - 1
          ? { ...f, form: { ...f.form, [name]: value } }
          : f,
      ),
    );
  const locked = disabled || pending;
  async function next() {
    setError(null);
    try {
      const outcome = advance(screen, frame.data, frame.form);
      if ("screen" in outcome) {
        if (frames.length >= 32)
          throw new Error("Static Flow navigation is limited to 32 steps.");
        setFrames((prior) => [
          ...prior,
          makeFrame(outcome.screen, outcome.data),
        ]);
      } else {
        setPending(true);
        if (
          await complete(
            frames.map((f) => ({ screen: f.screen, form: f.form })),
            outcome.response,
          )
        )
          setResult(outcome.response);
        else
          setError(
            "Completion was not accepted. Review the error and try again.",
          );
      }
    } catch (error) {
      setError(
        error instanceof Error
          ? error.message
          : "Could not continue this Flow.",
      );
    } finally {
      setPending(false);
    }
  }
  if (result)
    return (
      <div className="flow-result" role="status">
        <p>Flow completed.</p>
        <pre>{JSON.stringify(result, null, 2)}</pre>
      </div>
    );
  return (
    <FlowScreenForm
      screen={screen}
      data={frame.data}
      form={frame.form}
      step={frames.length}
      locked={locked}
      error={error}
      update={update}
      next={next}
      back={
        frames.length > 1
          ? () => {
              setError(null);
              setFrames((p) => p.slice(0, -1));
            }
          : undefined
      }
    />
  );
}
export function FlowScreenForm({
  screen,
  data,
  form,
  step,
  locked,
  error,
  update,
  next,
  back,
}: {
  screen: import("../../lib/protocol/flows").FlowScreen;
  data: Values;
  form: Values;
  step: number;
  locked: boolean;
  error: string | null;
  update: (name: string, value: unknown) => void;
  next: () => Promise<void>;
  back?: () => void;
}) {
  const frame = { data, form };
  let content;
  try {
    content = fields(screen).map((node, index) => {
      const title = label(node, frame.data, frame.form);
      if (node.type === "Footer")
        return (
          <Button key={index} variant="primary" type="submit" disabled={locked}>
            {title}
          </Button>
        );
      if (!isInput(node))
        return node.type === "TextHeading" ? (
          <h3 key={index}>{title}</h3>
        ) : node.type === "TextSubheading" ? (
          <h4 key={index}>{title}</h4>
        ) : node.type === "TextCaption" ? (
          <small key={index}>{title}</small>
        ) : (
          <p key={index}>{title}</p>
        );
      return (
        <FlowInput
          key={`${screen.id}:${node.name}`}
          node={node}
          title={title}
          data={frame.data}
          value={frame.form[node.name!]}
          disabled={locked}
          change={(v) => update(node.name!, v)}
        />
      );
    });
  } catch (error) {
    return (
      <p className="notice error" role="alert">
        {error instanceof Error
          ? error.message
          : "This Flow cannot be rendered."}
      </p>
    );
  }
  return (
    <div className="flow-player">
      <p className="flow-screen-title">
        {screen.title ?? "Flow"} <span className="muted">· Step {step}</span>
      </p>
      <Form
        onSubmit={(e) => {
          e.preventDefault();
          void next();
        }}
      >
        {content}
      </Form>
      {error && (
        <p className="notice error" role="alert">
          {error}
        </p>
      )}
      {back && (
        <Button type="button" disabled={locked} onClick={back}>
          Back
        </Button>
      )}
    </div>
  );
}
function FlowInput({
  node,
  title,
  data,
  value,
  disabled,
  change,
}: {
  node: FlowNode;
  title: string;
  data: Values;
  value: unknown;
  disabled: boolean;
  change: (value: unknown) => void;
}) {
  const common = { disabled, required: node.required === true };
  if (node.type === "OptIn")
    return (
      <label className="checkbox">
        <input
          type="checkbox"
          {...common}
          checked={value === true}
          onChange={(e) => change(e.target.checked)}
        />
        {title}
      </label>
    );
  if (node.type === "RadioButtonsGroup" || node.type === "CheckboxGroup") {
    const radio = node.type === "RadioButtonsGroup";
    return (
      <fieldset disabled={disabled}>
        <legend>
          {title}
          {node.required ? " *" : ""}
        </legend>
        {options(node, data).map((option) => (
          <label className="checkbox" key={option.id}>
            <input
              type={radio ? "radio" : "checkbox"}
              name={node.name}
              disabled={option.enabled === false}
              required={radio && node.required}
              checked={
                radio
                  ? value === option.id
                  : Array.isArray(value) && value.includes(option.id)
              }
              onChange={(e) =>
                change(
                  radio
                    ? option.id
                    : e.target.checked
                      ? [...(Array.isArray(value) ? value : []), option.id]
                      : (Array.isArray(value) ? value : []).filter(
                          (v) => v !== option.id,
                        ),
                )
              }
            />
            <span className="flow-choice-copy">
              <span>{option.title}</span>
              {option.description && <small>{option.description}</small>}
              {option.metadata && (
                <small className="muted">{option.metadata}</small>
              )}
            </span>
          </label>
        ))}
      </fieldset>
    );
  }
  if (node.type === "Dropdown")
    return (
      <label>
        {title}
        <select
          {...common}
          value={typeof value === "string" ? value : ""}
          onChange={(e) => change(e.target.value)}
        >
          <option value="">Choose an option</option>
          {options(node, data).map((option) => (
            <option
              key={option.id}
              value={option.id}
              disabled={option.enabled === false}
            >
              {[option.title, option.description, option.metadata]
                .filter(Boolean)
                .join(" · ")}
            </option>
          ))}
        </select>
      </label>
    );
  const text = typeof value === "string" ? value : "";
  if (node.type === "TextArea")
    return (
      <label>
        {title}
        <textarea
          {...common}
          maxLength={answerLimit(node)}
          value={text}
          onChange={(e) => change(e.target.value)}
        />
      </label>
    );
  const type =
    node.type === "DatePicker"
      ? "date"
      : node["input-type"] === "phone"
        ? "tel"
        : (node["input-type"] ?? "text");
  return (
    <label>
      {title}
      <input
        {...common}
        type={type}
        min={node["min-date"]}
        max={node["max-date"]}
        minLength={node["min-chars"]}
        maxLength={answerLimit(node)}
        value={text}
        onChange={(e) => change(e.target.value)}
      />
    </label>
  );
}
