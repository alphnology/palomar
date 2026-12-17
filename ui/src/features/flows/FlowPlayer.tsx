import { Button } from "../../components/ui/Primitives";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import type {
  FlowDefinition,
  FlowNode,
  FlowScreen,
} from "../../lib/protocol/flows";
import {
  advance,
  checkForm,
  fields,
  initialForm,
  isInput,
  label,
  options,
} from "./runtime";
import type { FlowStep, Values } from "./runtime";
import { Form } from "../../components/ui/Form";
import { FlowSheet, ManagedBy } from "./FlowSheet";
import { FlowInput, OptionList } from "./FlowFields";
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
  close?: () => void;
  business?: string;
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
  close,
  business,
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
      total={definition.screens.length}
      locked={locked}
      busy={pending}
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
      close={close}
      business={business}
    />
  );
}
export function FlowScreenForm({
  screen,
  data,
  form,
  step,
  total,
  locked,
  busy = false,
  error,
  update,
  next,
  back,
  close,
  business,
}: {
  screen: FlowScreen;
  data: Values;
  form: Values;
  step: number;
  /** Screens in the Flow, for the progress bar. */
  total: number;
  locked: boolean;
  busy?: boolean;
  error: string | null;
  update: (name: string, value: unknown) => void;
  next: () => Promise<void>;
  back?: () => void;
  close?: () => void;
  business?: string;
}) {
  // A Dropdown opens its options as a page of their own, like WhatsApp.
  const [picking, setPicking] = useState<FlowNode | null>(null);
  useEffect(() => setPicking(null), [screen.id]);
  // Coming back from the option page returns to where the Dropdown was.
  const body = useRef<HTMLDivElement>(null);
  const scrolled = useRef(0);
  useLayoutEffect(() => {
    if (!picking && body.current) body.current.scrollTop = scrolled.current;
  }, [picking]);
  const frame = { data, form };
  if (picking)
    return (
      <FlowSheet
        title={label(picking, frame.data, frame.form)}
        back={() => setPicking(null)}
        close={close}
      >
        <div className="flow-sheet-body flow-picker-page">
          <OptionList
            title={label(picking, frame.data, frame.form)}
            choices={options(picking, frame.data)}
            value={frame.form[picking.name!]}
            choose={(id) => {
              update(picking.name!, id);
              setPicking(null);
            }}
          />
        </div>
      </FlowSheet>
    );
  let content;
  let footer: string | undefined;
  let problem: string | null;
  try {
    content = fields(screen).map((node, index) => {
      const title = label(node, frame.data, frame.form);
      if (node.type === "Footer") {
        footer = title;
        return null;
      }
      if (!isInput(node) && title === "") return null;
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
          pick={() => {
            scrolled.current = body.current?.scrollTop ?? 0;
            setPicking(node);
          }}
        />
      );
    });
    // WhatsApp keeps the footer button disabled until the screen's answers are valid.
    problem = checkForm(screen, frame.data, frame.form);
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
    <FlowSheet
      title={screen.title ?? "Flow"}
      progress={step / Math.max(total, 1)}
      busy={busy}
      back={back && !locked ? back : undefined}
      close={close}
    >
      <Form
        className="flow-sheet-form"
        onSubmit={(e) => {
          e.preventDefault();
          void next();
        }}
      >
        <div className="flow-sheet-body" ref={body}>
          {content}
          {error && (
            <p className="notice error" role="alert">
              {error}
            </p>
          )}
        </div>
        {footer !== undefined && (
          <div className="flow-sheet-footer">
            <Button
              variant="primary"
              type="submit"
              disabled={locked || problem !== null}
            >
              {footer}
            </Button>
            {business && <ManagedBy business={business} />}
          </div>
        )}
      </Form>
    </FlowSheet>
  );
}
