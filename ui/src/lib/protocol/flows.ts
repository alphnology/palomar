export type FlowValue = unknown;
export interface FlowNode {
  type: string;
  text?: FlowValue;
  name?: string;
  label?: FlowValue;
  required?: boolean;
  children?: FlowNode[];
  "data-source"?: FlowValue;
  "init-value"?: FlowValue;
  "input-type"?: string;
  "min-chars"?: number;
  "max-chars"?: number;
  // TextArea's answer limit; TextInput uses max-chars.
  "max-length"?: number;
  "min-selected-items"?: number;
  "max-selected-items"?: number;
  "min-date"?: string;
  "max-date"?: string;
  "on-click-action"?: FlowAction;
}
export type FlowAction =
  | { name: "data_exchange"; payload: Record<string, unknown> }
  | { name: "complete"; payload: Record<string, unknown> }
  | {
      name: "navigate";
      next: { type: "screen"; name: string };
      payload: Record<string, unknown>;
    };
export interface FlowScreen {
  id: string;
  title?: string;
  terminal?: boolean;
  success?: boolean;
  refresh_on_back?: boolean;
  data?: Record<string, unknown>;
  layout: { type: "SingleColumnLayout"; children: FlowNode[] };
}
export interface FlowDefinition {
  data_api_version?: string;
  version: string;
  screens: FlowScreen[];
  routing_model?: Record<string, string[]>;
}
export interface SentFlow {
  endpoint?: boolean;
  init?: boolean;
  completed?: boolean;
  id: string;
  name: string;
  mode: "published" | "draft";
  token: string | null;
  cta: string;
  header: string | null;
  footer: string | null;
  screen: string;
  data: Record<string, unknown>;
  definition: FlowDefinition;
}
export function object(value: unknown): value is Record<string, unknown> {
  return !!value && typeof value === "object" && !Array.isArray(value);
}
function action(value: unknown): value is FlowAction {
  return (
    object(value) &&
    object(value.payload) &&
    (["complete", "data_exchange"].includes(String(value.name)) ||
      (value.name === "navigate" &&
        object(value.next) &&
        value.next.type === "screen" &&
        typeof value.next.name === "string"))
  );
}
function node(value: unknown, depth = 0): value is FlowNode {
  return (
    depth <= 1 &&
    object(value) &&
    typeof value.type === "string" &&
    ["name", "input-type", "min-date", "max-date"].every(
      (k) => value[k] === undefined || typeof value[k] === "string",
    ) &&
    (value.required === undefined || typeof value.required === "boolean") &&
    [
      "min-chars",
      "max-chars",
      "max-length",
      "min-selected-items",
      "max-selected-items",
    ].every(
      (k) =>
        value[k] === undefined ||
        (typeof value[k] === "number" &&
          Number.isSafeInteger(value[k]) &&
          value[k] >= 0),
    ) &&
    (value["on-click-action"] === undefined ||
      action(value["on-click-action"])) &&
    (value.children === undefined ||
      (Array.isArray(value.children) &&
        value.children.length <= 100 &&
        value.children.every((n) => node(n, depth + 1))))
  );
}
export function isDefinition(value: unknown): value is FlowDefinition {
  return (
    object(value) &&
    typeof value.version === "string" &&
    (value.data_api_version === undefined ||
      value.data_api_version === "3.0") &&
    (value.routing_model === undefined ||
      (object(value.routing_model) &&
        Object.values(value.routing_model).every(
          (v) => Array.isArray(v) && v.every((id) => typeof id === "string"),
        ))) &&
    Array.isArray(value.screens) &&
    value.screens.length > 0 &&
    value.screens.length <= 16 &&
    value.screens.every(
      (s) =>
        object(s) &&
        typeof s.id === "string" &&
        (s.title === undefined || typeof s.title === "string") &&
        (s.refresh_on_back === undefined ||
          typeof s.refresh_on_back === "boolean") &&
        (s.success === undefined || typeof s.success === "boolean") &&
        (s.terminal === undefined || typeof s.terminal === "boolean") &&
        (s.data === undefined || object(s.data)) &&
        object(s.layout) &&
        s.layout.type === "SingleColumnLayout" &&
        Array.isArray(s.layout.children) &&
        s.layout.children.length <= 50 &&
        s.layout.children.every((n) => node(n)),
    )
  );
}
export function isSentFlow(value: unknown): value is SentFlow {
  return (
    object(value) &&
    ["endpoint", "init", "completed"].every(
      (k) => value[k] === undefined || typeof value[k] === "boolean",
    ) &&
    typeof value.id === "string" &&
    typeof value.name === "string" &&
    ["published", "draft"].includes(String(value.mode)) &&
    (value.token === null || typeof value.token === "string") &&
    typeof value.cta === "string" &&
    (value.header === null || typeof value.header === "string") &&
    (value.footer === null || typeof value.footer === "string") &&
    typeof value.screen === "string" &&
    object(value.data) &&
    isDefinition(value.definition)
  );
}
