// A select that stays native while short and becomes a type-to-filter combobox when long,
// so hundreds of accounts, numbers, or users stay quick to reach by keyboard or pointer.
import { useId, useRef, useState } from "react";
import type { KeyboardEvent } from "react";
import { PAGE_SIZE } from "./Primitives";

export interface LongSelectOption {
  value: string;
  label: string;
  /** Secondary text, such as the owning business; also searchable. */
  detail?: string;
}

/** Native selects stay usable up to about a screenful of options. */
export const LONG_SELECT_THRESHOLD = 12;

export function matchesOption(option: LongSelectOption, query: string) {
  const text = query.trim().toLowerCase();
  if (!text) return true;
  return `${option.label} ${option.detail ?? ""} ${option.value}`
    .toLowerCase()
    .includes(text);
}

export function LongSelect({
  id,
  value,
  options,
  onChange,
  disabled = false,
  placeholder = "Choose…",
  "aria-label": ariaLabel,
  required = false,
  compactValue = false,
}: {
  id?: string;
  value: string;
  options: LongSelectOption[];
  onChange: (value: string) => void;
  disabled?: boolean;
  placeholder?: string;
  "aria-label"?: string;
  required?: boolean;
  /** Show only the label once chosen, when the detail is already on screen. */
  compactValue?: boolean;
}) {
  const generated = useId();
  const listId = `${id ?? generated}-options`;
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const [active, setActive] = useState(0);
  const input = useRef<HTMLInputElement>(null);
  const selected = options.find((option) => option.value === value);
  if (options.length <= LONG_SELECT_THRESHOLD)
    return (
      <select
        id={id}
        aria-label={ariaLabel}
        value={selected ? value : ""}
        disabled={disabled}
        required={required}
        onChange={(event) => onChange(event.target.value)}
      >
        {!selected && (
          <option value="" disabled>
            {placeholder}
          </option>
        )}
        {options.map((option) => (
          <option key={option.value} value={option.value}>
            {option.detail
              ? `${option.label} · ${option.detail}`
              : option.label}
          </option>
        ))}
      </select>
    );
  const matches = open
    ? options.filter((option) => matchesOption(option, query))
    : [];
  const shown = matches.slice(0, PAGE_SIZE);
  const current = Math.min(active, Math.max(shown.length - 1, 0));
  const optionId = (index: number) => `${listId}-${index}`;
  function close() {
    setOpen(false);
    setQuery("");
    setActive(0);
  }
  function pick(option: LongSelectOption | undefined) {
    if (option && option.value !== value) onChange(option.value);
    close();
  }
  function keyDown(event: KeyboardEvent<HTMLInputElement>) {
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      if (!open) {
        setOpen(true);
        return;
      }
      const step = event.key === "ArrowDown" ? 1 : -1;
      setActive(Math.min(Math.max(current + step, 0), shown.length - 1));
    } else if (event.key === "Enter" && open) {
      event.preventDefault();
      pick(shown[current]);
    } else if (event.key === "Escape" && open) {
      event.preventDefault();
      // Keep Escape from also closing an enclosing menu or dialog.
      event.stopPropagation();
      close();
    }
  }
  const label = selected
    ? selected.detail && !compactValue
      ? `${selected.label} · ${selected.detail}`
      : selected.label
    : "";
  return (
    <div className="long-select">
      <input
        ref={input}
        id={id}
        role="combobox"
        aria-label={ariaLabel}
        aria-expanded={open}
        aria-controls={listId}
        aria-autocomplete="list"
        aria-activedescendant={
          open && shown.length > 0 ? optionId(current) : undefined
        }
        autoComplete="off"
        spellCheck={false}
        disabled={disabled}
        required={required && !selected}
        placeholder={open ? `Search ${options.length}…` : placeholder}
        value={open ? query : label}
        onFocus={() => setOpen(true)}
        onClick={() => setOpen(true)}
        onBlur={close}
        onKeyDown={keyDown}
        onChange={(event) => {
          setOpen(true);
          setQuery(event.target.value);
          setActive(0);
        }}
      />
      <span className="long-select-chevron" aria-hidden="true" />
      {open && (
        <ul id={listId} role="listbox" className="long-select-list">
          {shown.map((option, index) => (
            <li
              key={option.value}
              id={optionId(index)}
              role="option"
              aria-selected={option.value === value}
              className={index === current ? "active" : undefined}
              // Keep focus in the input so blur does not close before the pick.
              onMouseDown={(event) => event.preventDefault()}
              onMouseEnter={() => setActive(index)}
              onClick={() => pick(option)}
            >
              <span>{option.label}</span>
              {option.detail && <small>{option.detail}</small>}
            </li>
          ))}
          {matches.length === 0 && (
            <li className="long-select-note" role="presentation">
              No matches for “{query.trim()}”.
            </li>
          )}
          {matches.length > shown.length && (
            <li className="long-select-note" role="presentation">
              {matches.length - shown.length} more; keep typing to narrow.
            </li>
          )}
        </ul>
      )}
    </div>
  );
}
