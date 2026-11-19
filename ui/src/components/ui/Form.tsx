import { useEffect, useRef, type FormHTMLAttributes } from "react";

/** The control facts an inline error message is built from. */
export interface ValidatedControl {
  validity: Pick<
    ValidityState,
    | "valid"
    | "valueMissing"
    | "typeMismatch"
    | "patternMismatch"
    | "tooShort"
    | "tooLong"
    | "rangeUnderflow"
    | "rangeOverflow"
    | "stepMismatch"
    | "badInput"
    | "customError"
  >;
  type: string;
  tagName: string;
  validationMessage: string;
  getAttribute(name: string): string | null;
}

/**
 * Plain words for why a control is invalid. Native messages vary by browser and
 * language, so only `setCustomValidity` text (written by us) is shown as is.
 * A control can name its own pattern rule with `data-pattern-error`.
 */
export function validationMessage(control: ValidatedControl): string {
  const { validity } = control;
  const attribute = (name: string) => control.getAttribute(name);
  const min = attribute("min");
  const max = attribute("max");
  if (validity.customError) return control.validationMessage;
  if (validity.valueMissing) {
    if (control.type === "checkbox") return "Tick this box to continue.";
    if (control.type === "radio") return "Choose one of these options.";
    if (control.tagName === "SELECT") return "Choose an option.";
    if (control.type === "file") return "Choose a file.";
    return "Fill in this field.";
  }
  if (validity.badInput)
    return control.type === "number" ? "Enter a number." : "Check this value.";
  if (validity.typeMismatch)
    return control.type === "email"
      ? "Enter an email address, like name@example.com."
      : control.type === "url"
        ? "Enter a full URL, starting with https:// or http://."
        : "Check this value.";
  if (validity.patternMismatch)
    return attribute("data-pattern-error") ?? "Check the format of this value.";
  if (validity.rangeUnderflow || validity.rangeOverflow) {
    if (min !== null && max !== null)
      return `Use a value from ${min} to ${max}.`;
    return validity.rangeUnderflow
      ? `Use a value of at least ${min}.`
      : `Use a value of at most ${max}.`;
  }
  if (validity.stepMismatch) {
    const step = attribute("step");
    return !step || step === "1"
      ? "Use a whole number."
      : `Use a multiple of ${step}.`;
  }
  if (validity.tooShort)
    return `Use at least ${attribute("minlength")} characters.`;
  if (validity.tooLong)
    return `Use at most ${attribute("maxlength")} characters.`;
  return "Check this value.";
}

type Control = HTMLInputElement | HTMLSelectElement | HTMLTextAreaElement;

function isControl(element: EventTarget | null): element is Control {
  return (
    element instanceof HTMLInputElement ||
    element instanceof HTMLSelectElement ||
    element instanceof HTMLTextAreaElement
  );
}

let sequence = 0;

/**
 * Shows one control's error under its field, or clears it. The message ends a
 * `Field` (after its hint) or its wrapping label, and the control points at it
 * with `aria-invalid` and `aria-describedby`.
 */
function showError(
  errors: Map<Control, HTMLElement>,
  control: Control,
  message: string | null,
) {
  let note = errors.get(control);
  if (!message) {
    if (!note) return;
    note.remove();
    errors.delete(control);
    control.removeAttribute("aria-invalid");
    const rest = (control.getAttribute("aria-describedby") ?? "")
      .split(" ")
      .filter((id) => id && id !== note!.id);
    if (rest.length) control.setAttribute("aria-describedby", rest.join(" "));
    else control.removeAttribute("aria-describedby");
    return;
  }
  if (!note) {
    note = document.createElement("small");
    note.className = "field-error";
    note.id = `field-error-${++sequence}`;
    const field = control.closest(".field");
    const label = control.closest("label");
    const toggle = control.type === "checkbox" || control.type === "radio";
    if (field) field.append(note);
    else if (label && !toggle) {
      // Inside a wrapping label (a grid cell) the note stays under its input.
      // aria-hidden keeps it out of the label's name; aria-describedby still
      // reads it, because references include hidden text.
      note.setAttribute("aria-hidden", "true");
      label.append(note);
    } else (label ?? control).after(note);
    errors.set(control, note);
    const described = control.getAttribute("aria-describedby");
    control.setAttribute(
      "aria-describedby",
      described ? `${described} ${note.id}` : note.id,
    );
  }
  control.setAttribute("aria-invalid", "true");
  note.textContent = message;
}

/**
 * A form that checks its native constraints (`required`, `pattern`, `min`, …)
 * itself, so errors appear as text under each field instead of browser bubbles.
 * Invalid submits stop before `onSubmit` and focus the first invalid field.
 * A field is rechecked when it loses focus after an edit, and an error clears
 * as soon as its field becomes valid.
 */
export function Form({
  onSubmit,
  children,
  ...props
}: FormHTMLAttributes<HTMLFormElement>) {
  const form = useRef<HTMLFormElement>(null);
  const errors = useRef(new Map<Control, HTMLElement>());
  const edited = useRef(new WeakSet<Control>());
  const tried = useRef(false);
  const check = (target: Control) => {
    // A radio group shares one error, shown under its first option.
    const control =
      target.type === "radio" && target.form
        ? (([...target.form.elements].find(
            (element) =>
              element instanceof HTMLInputElement &&
              element.type === "radio" &&
              element.name === target.name,
          ) as Control | undefined) ?? target)
        : target;
    showError(
      errors.current,
      control,
      control.disabled || control.validity.valid
        ? null
        : validationMessage(control),
    );
  };
  // Errors for fields that were removed or disabled must not linger.
  const prune = () => {
    for (const [control, note] of errors.current)
      if (!control.isConnected || !form.current?.contains(control)) {
        note.remove();
        errors.current.delete(control);
      } else if (control.disabled) check(control);
  };
  useEffect(() => {
    const root = form.current;
    if (!root) return;
    const input = (event: Event) => {
      if (!isControl(event.target)) return;
      edited.current.add(event.target);
      // Fix-as-you-type: only clear or update errors that are already showing.
      if (errors.current.has(event.target) || event.target.type === "radio")
        check(event.target);
    };
    const blur = (event: FocusEvent) => {
      if (!isControl(event.target)) return;
      // Heading for this form's submit button, the submit checks everything;
      // an error appearing now would shift the button out from under the click.
      const next = event.relatedTarget;
      if (
        (next instanceof HTMLButtonElement ||
          next instanceof HTMLInputElement) &&
        next.type === "submit" &&
        next.form === root
      )
        return;
      if (tried.current || edited.current.has(event.target))
        check(event.target);
    };
    root.addEventListener("input", input);
    root.addEventListener("change", input);
    root.addEventListener("focusout", blur);
    const observer = new MutationObserver(prune);
    observer.observe(root, {
      childList: true,
      subtree: true,
      attributes: true,
      attributeFilter: ["disabled"],
    });
    const current = errors.current;
    return () => {
      root.removeEventListener("input", input);
      root.removeEventListener("change", input);
      root.removeEventListener("focusout", blur);
      observer.disconnect();
      for (const note of current.values()) note.remove();
      current.clear();
    };
  }, []);
  return (
    <form
      {...props}
      ref={form}
      noValidate
      onSubmit={(event) => {
        tried.current = true;
        const controls = [...event.currentTarget.elements].filter(isControl);
        controls.forEach(check);
        prune();
        const invalid = controls.find(
          (control) => !control.disabled && !control.validity.valid,
        );
        if (invalid) {
          event.preventDefault();
          invalid.focus();
          return;
        }
        onSubmit?.(event);
      }}
    >
      {children}
    </form>
  );
}
