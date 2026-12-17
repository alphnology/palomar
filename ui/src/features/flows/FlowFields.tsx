import { useState, type KeyboardEvent } from "react";
import type { FlowNode } from "../../lib/protocol/flows";
import { answerLimit, options } from "./runtime";
import type { Option, Values } from "./runtime";

/** WhatsApp marks optional fields instead of required ones. */
function withOptional(title: string, node: FlowNode) {
  return node.required ? title : `${title} (Optional)`;
}

export type FieldProps = {
  node: FlowNode;
  title: string;
  data: Values;
  value: unknown;
  disabled: boolean;
  change: (value: unknown) => void;
  /** Opens the full-screen option list for a Dropdown. */
  pick: () => void;
};

export function FlowInput(props: FieldProps) {
  const { node } = props;
  if (node.type === "OptIn") return <OptInField {...props} />;
  if (node.type === "RadioButtonsGroup" || node.type === "CheckboxGroup")
    return <ChoiceGroup {...props} />;
  if (node.type === "Dropdown") return <DropdownField {...props} />;
  if (node.type === "DatePicker") return <DateField {...props} />;
  return <TextField {...props} />;
}

function OptInField({ node, title, value, disabled, change }: FieldProps) {
  return (
    <label className="flow-optin">
      <input
        type="checkbox"
        disabled={disabled}
        required={node.required === true}
        checked={value === true}
        onChange={(e) => change(e.target.checked)}
      />
      <span>{node.required ? title : `(Optional) ${title}`}</span>
    </label>
  );
}

/** "Choose 1 to 3 options." under a CheckboxGroup, from its selection limits. */
function selectionHint(node: FlowNode): string | null {
  const min = node["min-selected-items"];
  const max = node["max-selected-items"];
  if (min && max) return `Choose ${min} to ${max} options.`;
  if (max) return `Choose up to ${max} options.`;
  if (min) return `Choose at least ${min} options.`;
  return null;
}

function ChoiceGroup({
  node,
  title,
  data,
  value,
  disabled,
  change,
}: FieldProps) {
  const radio = node.type === "RadioButtonsGroup";
  const hint = radio ? null : selectionHint(node);
  const chosen = Array.isArray(value) ? value : [];
  return (
    <fieldset className="flow-choices" disabled={disabled}>
      <legend>
        {withOptional(title, node)}
        {hint && <small>{hint}</small>}
      </legend>
      {options(node, data).map((option) => (
        <label className="flow-choice" key={option.id}>
          <OptionCopy option={option} />
          <input
            type={radio ? "radio" : "checkbox"}
            name={node.name}
            disabled={option.enabled === false}
            required={radio && node.required}
            checked={radio ? value === option.id : chosen.includes(option.id)}
            onChange={(e) =>
              change(
                radio
                  ? option.id
                  : e.target.checked
                    ? [...chosen, option.id]
                    : chosen.filter((v) => v !== option.id),
              )
            }
          />
        </label>
      ))}
    </fieldset>
  );
}

export function OptionCopy({ option }: { option: Option }) {
  return (
    <span className="flow-choice-copy">
      <span>{option.title}</span>
      {option.description && <small>{option.description}</small>}
      {option.metadata && <small>{option.metadata}</small>}
    </span>
  );
}

function TextField({ node, title, value, disabled, change }: FieldProps) {
  const text = typeof value === "string" ? value : "";
  const limit = answerLimit(node);
  const common = {
    disabled,
    required: node.required === true,
    maxLength: limit,
    // The label sits in the field until there is text, as on WhatsApp.
    placeholder: " ",
    value: text,
  };
  if (node.type === "TextArea")
    return (
      <div className="flow-field-wrap">
        <label className="flow-field flow-field-area">
          <textarea {...common} onChange={(e) => change(e.target.value)} />
          <span className="flow-field-label">{withOptional(title, node)}</span>
        </label>
        <small className="flow-counter" aria-hidden="true">
          {Array.from(text).length} / {limit}
        </small>
      </div>
    );
  const type =
    node["input-type"] === "phone" ? "tel" : (node["input-type"] ?? "text");
  return (
    <label className="flow-field">
      <input
        {...common}
        type={type}
        minLength={node["min-chars"]}
        onChange={(e) => change(e.target.value)}
      />
      <span className="flow-field-label">{withOptional(title, node)}</span>
    </label>
  );
}

/** A field that opens something else: the Dropdown's list or the date wheels. */
function PickerField({
  title,
  shown,
  disabled,
  open,
  clear,
  chevron,
}: {
  title: string;
  shown: string;
  disabled: boolean;
  open: () => void;
  clear: () => void;
  chevron: boolean;
}) {
  return (
    <div className="flow-field flow-picker-field" data-filled={shown !== ""}>
      <button
        type="button"
        aria-haspopup="dialog"
        disabled={disabled}
        onClick={open}
      >
        <span className="flow-field-label">{title}</span>
        <span className="flow-field-value">{shown}</span>
      </button>
      {shown !== "" ? (
        <button
          type="button"
          className="flow-field-clear"
          aria-label={`Clear ${title}`}
          disabled={disabled}
          onClick={clear}
        >
          <svg viewBox="0 0 24 24" aria-hidden="true">
            <path d="M12 2a10 10 0 1 0 0 20 10 10 0 0 0 0-20Zm0 18.3a8.3 8.3 0 1 1 0-16.6 8.3 8.3 0 0 1 0 16.6Zm3.5-12.9L12 10.8 8.5 7.4 7.4 8.5l3.4 3.5-3.4 3.5 1.1 1.1 3.5-3.4 3.5 3.4 1.1-1.1-3.4-3.5 3.4-3.5-1.1-1.1Z" />
          </svg>
        </button>
      ) : (
        chevron && (
          <svg className="flow-field-chevron" viewBox="0 0 24 24">
            <path d="m9.4 6-1.4 1.4 4.6 4.6-4.6 4.6L9.4 18l6-6-6-6Z" />
          </svg>
        )
      )}
    </div>
  );
}

function DropdownField({
  node,
  title,
  data,
  value,
  disabled,
  change,
  pick,
}: FieldProps) {
  const chosen = options(node, data).find((o) => o.id === value);
  return (
    <PickerField
      title={withOptional(title, node)}
      shown={chosen?.title ?? ""}
      disabled={disabled}
      open={pick}
      clear={() => change("")}
      chevron
    />
  );
}

/** The page a Dropdown opens: every option, the chosen one in green with a check. */
export function OptionList({
  title,
  choices,
  value,
  choose,
}: {
  title: string;
  choices: Option[];
  value: unknown;
  choose: (id: string) => void;
}) {
  const select = (option: Option) => {
    if (option.enabled !== false) choose(option.id);
  };
  return (
    <ul className="flow-option-list" role="listbox" aria-label={title}>
      {choices.map((option) => (
        <li
          key={option.id}
          role="option"
          tabIndex={option.enabled === false ? -1 : 0}
          aria-selected={value === option.id}
          aria-disabled={option.enabled === false}
          onClick={() => select(option)}
          onKeyDown={(event) => {
            if (event.key !== "Enter" && event.key !== " ") return;
            event.preventDefault();
            select(option);
          }}
        >
          <OptionCopy option={option} />
          {value === option.id && (
            <svg viewBox="0 0 24 24" aria-hidden="true">
              <path d="M9 16.2 4.8 12l-1.4 1.4L9 19 21 7l-1.4-1.4L9 16.2Z" />
            </svg>
          )}
        </li>
      ))}
    </ul>
  );
}

const MONTHS = [
  "Jan",
  "Feb",
  "Mar",
  "Apr",
  "May",
  "Jun",
  "Jul",
  "Aug",
  "Sep",
  "Oct",
  "Nov",
  "Dec",
];

interface Day {
  year: number;
  month: number; // 0-11
  day: number;
}

function parseDay(value: unknown): Day | null {
  if (typeof value !== "string") return null;
  const match = /^(\d{4})-(\d{2})-(\d{2})$/.exec(value);
  if (!match) return null;
  const [, year, month, day] = match.map(Number) as [
    number,
    number,
    number,
    number,
  ];
  return { year, month: month - 1, day };
}

function formatDay({ year, month, day }: Day): string {
  return `${year}-${String(month + 1).padStart(2, "0")}-${String(day).padStart(2, "0")}`;
}

function daysIn(year: number, month: number) {
  return new Date(Date.UTC(year, month + 1, 0)).getUTCDate();
}

function today(): Day {
  const now = new Date();
  return { year: now.getFullYear(), month: now.getMonth(), day: now.getDate() };
}

function DateField({ node, title, value, disabled, change }: FieldProps) {
  const [open, setOpen] = useState(false);
  const day = parseDay(value);
  return (
    <>
      <PickerField
        title={withOptional(title, node)}
        shown={day ? `${MONTHS[day.month]} ${day.day} ${day.year}` : ""}
        disabled={disabled}
        open={() => setOpen(true)}
        clear={() => change("")}
        chevron={false}
      />
      {open && (
        <DateWheels
          initial={day ?? today()}
          min={node["min-date"]}
          max={node["max-date"]}
          cancel={() => setOpen(false)}
          confirm={(chosen) => {
            change(chosen);
            setOpen(false);
          }}
        />
      )}
    </>
  );
}

/** WhatsApp's "Select date" dialog: month, day and year wheels with Cancel and OK. */
function DateWheels({
  initial,
  min,
  max,
  cancel,
  confirm,
}: {
  initial: Day;
  min?: string;
  max?: string;
  cancel: () => void;
  confirm: (value: string) => void;
}) {
  const [day, setDay] = useState(initial);
  const years = {
    first: parseDay(min)?.year ?? initial.year - 100,
    last: parseDay(max)?.year ?? initial.year + 100,
  };
  const set = (next: Partial<Day>) =>
    setDay((prior) => {
      const merged = { ...prior, ...next };
      return {
        ...merged,
        day: Math.min(merged.day, daysIn(merged.year, merged.month)),
      };
    });
  const clamp = (value: string) => {
    if (min && value < min) return min;
    if (max && value > max) return max;
    return value;
  };
  return (
    <div
      className="flow-date-backdrop"
      onKeyDown={(event) => {
        if (event.key !== "Escape") return;
        event.stopPropagation();
        cancel();
      }}
    >
      <div className="flow-date-dialog" role="dialog" aria-label="Select date">
        <p className="flow-date-title">Select date</p>
        <div className="flow-wheels">
          <Wheel
            label="Month"
            values={MONTHS.map((name, index) => ({ value: index, text: name }))}
            value={day.month}
            change={(month) => set({ month })}
          />
          <Wheel
            label="Day"
            values={Array.from(
              { length: daysIn(day.year, day.month) },
              (_, index) => ({ value: index + 1, text: String(index + 1) }),
            )}
            value={day.day}
            change={(value) => set({ day: value })}
          />
          <Wheel
            label="Year"
            values={Array.from(
              { length: years.last - years.first + 1 },
              (_, index) => ({
                value: years.first + index,
                text: String(years.first + index),
              }),
            )}
            value={day.year}
            change={(year) => set({ year })}
          />
        </div>
        <div className="flow-date-actions">
          <button type="button" onClick={cancel}>
            Cancel
          </button>
          <button
            type="button"
            autoFocus
            onClick={() => confirm(clamp(formatDay(day)))}
          >
            OK
          </button>
        </div>
      </div>
    </div>
  );
}

/** One wheel: the chosen value between its neighbours; click, scroll or use the arrows. */
function Wheel({
  label,
  values,
  value,
  change,
}: {
  label: string;
  values: { value: number; text: string }[];
  value: number;
  change: (value: number) => void;
}) {
  const index = Math.max(
    0,
    values.findIndex((v) => v.value === value),
  );
  const step = (by: number) => {
    const next = values[index + by];
    if (next) change(next.value);
  };
  return (
    <div
      className="flow-wheel"
      role="spinbutton"
      tabIndex={0}
      aria-label={label}
      aria-valuenow={value}
      aria-valuetext={values[index]?.text}
      onWheel={(event) => step(event.deltaY > 0 ? 1 : -1)}
      onKeyDown={(event: KeyboardEvent) => {
        if (event.key === "ArrowUp") step(-1);
        else if (event.key === "ArrowDown") step(1);
        else return;
        event.preventDefault();
      }}
    >
      <button type="button" tabIndex={-1} onClick={() => step(-1)}>
        {values[index - 1]?.text ?? ""}
      </button>
      <span className="flow-wheel-current">{values[index]?.text}</span>
      <button type="button" tabIndex={-1} onClick={() => step(1)}>
        {values[index + 1]?.text ?? ""}
      </button>
    </div>
  );
}
