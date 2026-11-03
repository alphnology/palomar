import { isDefinition, object } from "../../lib/protocol/flows";
import type {
  FlowDefinition,
  FlowNode,
  FlowScreen,
} from "../../lib/protocol/flows";
export type Values = Record<string, unknown>;
export interface FlowStep {
  screen: string;
  form: Values;
}
const inputs = [
  "TextInput",
  "TextArea",
  "Dropdown",
  "RadioButtonsGroup",
  "CheckboxGroup",
  "OptIn",
  "DatePicker",
];
const text = ["TextHeading", "TextSubheading", "TextBody", "TextCaption"];
export const fields = (screen: FlowScreen): FlowNode[] =>
  screen.layout.children.flatMap((n) =>
    n.type === "Form" ? (n.children ?? []) : [n],
  );
export const isInput = (node: FlowNode) => inputs.includes(node.type);
function fail(): never {
  throw new Error(
    "This static preview supports text, Form, inputs, choices, OptIn, DatePicker and navigate/complete Footers with exact data/form references.",
  );
}
export function resolve(value: unknown, data: Values, form: Values): unknown {
  if (typeof value === "string" && value.includes("${")) {
    const match = /^\$\{(data|form)\.([A-Za-z0-9_]{1,80})\}$/.exec(value);
    if (!match) return fail();
    const values = match[1] === "data" ? data : form;
    if (!Object.hasOwn(values, match[2]!))
      throw new Error(`Missing Flow value: ${match[2]}`);
    return values[match[2]!];
  }
  if (Array.isArray(value)) return value.map((v) => resolve(v, data, form));
  if (object(value))
    return Object.fromEntries(
      Object.entries(value).map(([k, v]) => [k, resolve(v, data, form)]),
    );
  return value;
}
export function initialForm(screen: FlowScreen, data: Values): Values {
  const nodes = fields(screen);
  const form = Object.fromEntries(
    nodes
      .filter(isInput)
      .map((n) => [
        n.name!,
        n["init-value"] !== undefined
          ? resolve(n["init-value"], data, {})
          : n.type === "OptIn"
            ? false
            : n.type === "CheckboxGroup"
              ? []
              : "",
      ]),
  );
  for (const node of nodes) label(node, data, form);
  const initialScreen = {
    ...screen,
    layout: {
      ...screen.layout,
      children: nodes.map((n) => ({
        ...n,
        required: false,
        "min-chars": 0,
        "min-selected-items": 0,
      })),
    },
  };
  const error = checkForm(initialScreen, data, form);
  if (error) throw new Error(error);
  return form;
}
export function examples(screen: FlowScreen): Values {
  return Object.fromEntries(
    Object.entries(screen.data ?? {})
      .filter(([, v]) => object(v) && Object.hasOwn(v, "__example__"))
      .map(([k, v]) => [k, (v as Values).__example__]),
  );
}
function bounded(value: string, max: number) {
  return (
    !!value.trim() &&
    Array.from(value).length <= max &&
    !/[\u0000-\u0009\u000b-\u001f\u007f]/u.test(value)
  );
}
function validDate(value: string) {
  if (!/^\d{4}-\d{2}-\d{2}$/.test(value) || value.startsWith("0000"))
    return false;
  const date = new Date(value + "T00:00:00Z");
  return (
    Number.isFinite(date.getTime()) && date.toISOString().slice(0, 10) === value
  );
}
export function label(node: FlowNode, data: Values, form: Values): string {
  const value = resolve(node.text ?? node.label, data, form);
  if (
    typeof value !== "string" ||
    !bounded(value, node.type === "Footer" ? 35 : 1024)
  )
    return fail();
  return value;
}
export interface Option {
  id: string;
  title: string;
  description?: string;
  metadata?: string;
  enabled?: boolean;
}
export function options(node: FlowNode, data: Values): Option[] {
  const value = resolve(node["data-source"], data, {});
  if (
    !Array.isArray(value) ||
    value.length < 1 ||
    value.length > 50 ||
    new Set(value.map((v) => (object(v) ? v.id : undefined))).size !==
      value.length ||
    !value.every(
      (v) =>
        object(v) &&
        typeof v.id === "string" &&
        bounded(v.id, 80) &&
        typeof v.title === "string" &&
        bounded(v.title, 80) &&
        Object.keys(v).every((key) =>
          ["id", "title", "description", "metadata", "enabled"].includes(key),
        ) &&
        (v.enabled === undefined || typeof v.enabled === "boolean") &&
        (
          [
            ["description", 300],
            ["metadata", 20],
          ] as const
        ).every(
          ([key, max]) =>
            v[key] === undefined ||
            (typeof v[key] === "string" && bounded(v[key], max)),
        ),
    )
  )
    return fail();
  return value as Option[];
}
const common = ["type", "name", "label", "required", "init-value"];
const properties: Record<string, string[]> = {
  TextHeading: ["type", "text"],
  TextSubheading: ["type", "text"],
  TextBody: ["type", "text"],
  TextCaption: ["type", "text"],
  Form: ["type", "name", "children"],
  TextInput: [...common, "input-type", "min-chars", "max-chars"],
  TextArea: [...common, "min-chars", "max-chars"],
  Dropdown: [...common, "data-source"],
  RadioButtonsGroup: [...common, "data-source"],
  CheckboxGroup: [
    ...common,
    "data-source",
    "min-selected-items",
    "max-selected-items",
  ],
  OptIn: common,
  DatePicker: [...common, "min-date", "max-date"],
  Footer: ["type", "label", "on-click-action"],
};
function keys(value: object, allowed: string[]) {
  if (Object.keys(value).some((k) => !allowed.includes(k))) fail();
}
function expressions(value: unknown, allowForm: boolean) {
  if (
    typeof value === "string" &&
    value.includes("${") &&
    !new RegExp(
      `^\\$\\{(${allowForm ? "data|form" : "data"})\\.[A-Za-z0-9_]{1,80}\\}$`,
    ).test(value)
  )
    fail();
  if (Array.isArray(value)) value.forEach((v) => expressions(v, allowForm));
  else if (object(value))
    Object.values(value).forEach((v) => expressions(v, allowForm));
}
export function readDefinition(raw: string): FlowDefinition {
  if (new TextEncoder().encode(raw).length > 16384)
    throw new Error(
      "Static previews and messages support definitions up to 16 KiB.",
    );
  const value: unknown = JSON.parse(raw);
  if (!isDefinition(value)) return fail();
  keys(value, ["version", "screens", "routing_model", "data_api_version"]);
  if (!/^\d{1,2}\.\d{1,2}$/.test(value.version)) return fail();
  const ids = new Set(value.screens.map((s) => s.id));
  if (
    ids.size !== value.screens.length ||
    !value.screens.some((s) => s.terminal)
  )
    return fail();
  for (const screen of value.screens) {
    keys(screen, [
      "id",
      "title",
      "terminal",
      "success",
      "data",
      "layout",
      "refresh_on_back",
    ]);
    keys(screen.layout, ["type", "children"]);
    if (
      (value.data_api_version && screen.id === "SUCCESS") ||
      (!value.data_api_version && screen.refresh_on_back)
    )
      return fail();
    if (!/^[A-Za-z0-9_]{1,80}$/.test(screen.id)) return fail();
    for (const node of screen.layout.children)
      if (node.type === "Form") {
        keys(node, properties.Form!);
        if (!node.name || !/^[A-Za-z0-9_]{1,80}$/.test(node.name))
          return fail();
      }
    const nodes = fields(screen);
    if (nodes.length > 100) return fail();
    const names = nodes.filter(isInput).map((n) => n.name);
    if (
      new Set(names).size !== names.length ||
      names.some((n) => !n || !/^[A-Za-z0-9_]{1,80}$/.test(n))
    )
      return fail();
    if (nodes.filter((n) => n.type === "Footer").length !== 1) return fail();
    for (const n of nodes) {
      keys(n, properties[n.type] ?? []);
      for (const v of [n.text, n.label, n["init-value"], n["data-source"]])
        expressions(v, false);
      if (
        text.includes(n.type)
          ? typeof n.text !== "string"
          : typeof n.label !== "string"
      )
        return fail();
      if (
        (n["max-chars"] ?? 1024) > 1024 ||
        (n["min-chars"] ?? 0) > (n["max-chars"] ?? 1024) ||
        (n["max-selected-items"] ?? 50) > 50 ||
        (n["min-selected-items"] ?? 0) > (n["max-selected-items"] ?? 50)
      )
        return fail();
      if (
        [n["min-date"], n["max-date"]].some(
          (v) => v !== undefined && !validDate(v),
        ) ||
        (n["min-date"] && n["max-date"] && n["min-date"] > n["max-date"])
      )
        return fail();
      if (
        n["input-type"] &&
        !["text", "email", "phone", "number", "password"].includes(
          n["input-type"],
        )
      )
        return fail();
      if (
        ["Dropdown", "RadioButtonsGroup", "CheckboxGroup"].includes(n.type) &&
        n["data-source"] === undefined
      )
        return fail();
      if (
        !inputs.includes(n.type) &&
        !text.includes(n.type) &&
        n.type !== "Footer"
      )
        return fail();
      if (n.type === "Footer") {
        const a = n["on-click-action"];
        if (a) {
          keys(
            a,
            a.name === "navigate"
              ? ["name", "next", "payload"]
              : ["name", "payload"],
          );
          expressions(a.payload, true);
          if (a.name === "navigate") keys(a.next, ["type", "name"]);
        }
        if (
          !a ||
          (a.name === "data_exchange"
            ? value.data_api_version !== "3.0"
            : screen.terminal
              ? a.name !== "complete"
              : a.name !== "navigate" || !ids.has(a.next.name))
        )
          return fail();
      }
    }
  }
  if (value.routing_model)
    for (const [id, targets] of Object.entries(value.routing_model))
      if (!ids.has(id) || targets.some((t) => !ids.has(t))) return fail();
  return value;
}
export function checkForm(
  screen: FlowScreen,
  data: Values,
  form: Values,
): string | null {
  if (
    [data, form].some(
      (v) => new TextEncoder().encode(JSON.stringify(v)).length > 8192,
    )
  )
    return "Flow data and forms must fit 8 KiB.";
  for (const n of fields(screen).filter(isInput)) {
    const v = form[n.name!];
    const title = label(n, data, form);
    const choices = ["Dropdown", "RadioButtonsGroup", "CheckboxGroup"].includes(
      n.type,
    )
      ? options(n, data)
      : [];
    if (n.type === "OptIn") {
      if (typeof v !== "boolean" || (n.required && !v))
        return `${title} is required.`;
      continue;
    }
    if (n.type === "CheckboxGroup") {
      if (
        !Array.isArray(v) ||
        new Set(v).size !== v.length ||
        v.length < Math.max(n["min-selected-items"] ?? 0, n.required ? 1 : 0) ||
        v.length > (n["max-selected-items"] ?? 50) ||
        v.some((s) => !choices.some((o) => o.id === s && o.enabled !== false))
      )
        return `Check ${title}.`;
      continue;
    }
    if (typeof v !== "string" || (n.required && !v.trim()))
      return `${title} is required.`;
    if (
      v &&
      (Array.from(v).length < (n["min-chars"] ?? 0) ||
        Array.from(v).length > (n["max-chars"] ?? 1024))
    )
      return `Check the length of ${title}.`;
    if (
      v &&
      n.type === "DatePicker" &&
      (!validDate(v) ||
        (n["min-date"] && v < n["min-date"]) ||
        (n["max-date"] && v > n["max-date"]))
    )
      return `Check ${title}.`;
    if (
      v &&
      n["input-type"] === "number" &&
      (!v.trim() || !Number.isFinite(Number(v)))
    )
      return `Check ${title}.`;
    if (v && n["input-type"] === "email" && !/^[^@\s]+@[^\s]+$/.test(v))
      return `Check ${title}.`;
    if (v && !bounded(v, 1024)) return `Check ${title}.`;
    if (
      v &&
      ["Dropdown", "RadioButtonsGroup"].includes(n.type) &&
      !choices.some((o) => o.id === v && o.enabled !== false)
    )
      return `Choose an option for ${title}.`;
  }
  return null;
}
export function advance(
  screen: FlowScreen,
  data: Values,
  form: Values,
): { screen: string; data: Values } | { response: Values } {
  const error = checkForm(screen, data, form);
  if (error) throw new Error(error);
  const action = fields(screen).find((n) => n.type === "Footer")?.[
    "on-click-action"
  ];
  if (!action) return fail();
  const payload = resolve(action.payload, data, form);
  if (!object(payload)) return fail();
  if (new TextEncoder().encode(JSON.stringify(payload)).length > 8192)
    throw new Error("Flow data and results must fit 8 KiB.");
  return action.name === "navigate"
    ? { screen: action.next.name, data: payload }
    : action.name === "complete"
      ? { response: payload }
      : (() => {
          throw new Error(
            "Send this Flow and open it in the simulator to call its endpoint.",
          );
        })();
}
