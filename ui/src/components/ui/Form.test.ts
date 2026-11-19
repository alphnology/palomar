import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { expect, it } from "vitest";
import { Form, validationMessage, type ValidatedControl } from "./Form";

const valid = {
  valid: true,
  valueMissing: false,
  typeMismatch: false,
  patternMismatch: false,
  tooShort: false,
  tooLong: false,
  rangeUnderflow: false,
  rangeOverflow: false,
  stepMismatch: false,
  badInput: false,
  customError: false,
};
function control(
  invalid: Partial<typeof valid>,
  {
    type = "text",
    tagName = "INPUT",
    attributes = {},
    message = "",
  }: {
    type?: string;
    tagName?: string;
    attributes?: Record<string, string>;
    message?: string;
  } = {},
): ValidatedControl {
  return {
    validity: { ...valid, valid: false, ...invalid },
    type,
    tagName,
    validationMessage: message,
    getAttribute: (name) => attributes[name] ?? null,
  };
}

it("explains each failed constraint in plain words", () => {
  expect(validationMessage(control({ valueMissing: true }))).toBe(
    "Fill in this field.",
  );
  expect(
    validationMessage(
      control(
        { valueMissing: true },
        { type: "select-one", tagName: "SELECT" },
      ),
    ),
  ).toBe("Choose an option.");
  expect(
    validationMessage(control({ valueMissing: true }, { type: "checkbox" })),
  ).toBe("Tick this box to continue.");
  expect(
    validationMessage(control({ typeMismatch: true }, { type: "email" })),
  ).toMatch(/email address/);
  expect(
    validationMessage(control({ typeMismatch: true }, { type: "url" })),
  ).toMatch(/https:\/\//);
  expect(
    validationMessage(
      control(
        { rangeOverflow: true },
        { type: "number", attributes: { min: "1", max: "1000" } },
      ),
    ),
  ).toBe("Use a value from 1 to 1000.");
  expect(
    validationMessage(
      control({ rangeUnderflow: true }, { attributes: { min: "-90" } }),
    ),
  ).toBe("Use a value of at least -90.");
  expect(
    validationMessage(control({ stepMismatch: true }, { type: "number" })),
  ).toBe("Use a whole number.");
  expect(
    validationMessage(control({ badInput: true }, { type: "number" })),
  ).toBe("Enter a number.");
  expect(
    validationMessage(
      control({ tooShort: true }, { attributes: { minlength: "3" } }),
    ),
  ).toBe("Use at least 3 characters.");
});

it("uses a field's own pattern rule and our custom messages verbatim", () => {
  expect(validationMessage(control({ patternMismatch: true }))).toBe(
    "Check the format of this value.",
  );
  expect(
    validationMessage(
      control(
        { patternMismatch: true },
        { attributes: { "data-pattern-error": "Use six digits." } },
      ),
    ),
  ).toBe("Use six digits.");
  expect(
    validationMessage(
      control(
        { customError: true, valueMissing: true },
        { message: "Pick a later date." },
      ),
    ),
  ).toBe("Pick a later date.");
});

it("turns off native validation bubbles", () => {
  const html = renderToStaticMarkup(
    createElement(
      Form,
      { className: "x" },
      createElement("input", { required: true }),
    ),
  );
  expect(html).toContain('<form class="x" noValidate="">');
});
