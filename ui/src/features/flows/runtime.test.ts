import { createElement } from "react";
import { describe, it, expect } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { FlowPlayer } from "./FlowPlayer";
import { OptionList } from "./FlowFields";
import { endpointSample, sample } from "./sample";
import { readDefinition, initialForm, advance, resolve } from "./runtime";
import { createFlowDraftStore } from "./drafts";
import { isSentFlow } from "../../lib/protocol/flows";
import choiceFlow from "../../../../tests/fixtures/choice-flow.json";
import fieldNameCases from "../../../../tests/fixtures/flow-field-name-cases.json";
import { checkForm, examples, label, options, type Option } from "./runtime";

describe("isolated endpoint field-name controls", () => {
  for (const testCase of fieldNameCases) {
    it(`preserves ${testCase.case} in the data payload`, () => {
      const keys = Object.keys(testCase.input);
      const payload = Object.fromEntries(
        keys.map((key) => [key, `\${form.${key}}`]),
      );
      const definition = readDefinition(
        JSON.stringify({
          version: "7.3",
          data_api_version: "3.0",
          routing_model: { DETAILS: [] },
          screens: [
            {
              id: "DETAILS",
              terminal: true,
              layout: {
                type: "SingleColumnLayout",
                children: [
                  ...keys.map((name) => ({
                    type: "TextInput",
                    name,
                    label: "Value",
                    required: true,
                  })),
                  {
                    type: "Footer",
                    label: "Continue",
                    "on-click-action": { name: "data_exchange", payload },
                  },
                ],
              },
            },
          ],
        }),
      );
      const screen = definition.screens[0]!;
      expect(Object.keys(initialForm(screen, {}))).toEqual(keys);
      expect(checkForm(screen, {}, testCase.input)).toBeNull();
      expect(resolve(payload, {}, testCase.input)).toEqual(
        testCase.expected_data,
      );
    });
  }
});

describe("rich Flow choices", () => {
  const screen = readDefinition(JSON.stringify(choiceFlow)).screens[0]!;
  const data = examples(screen);
  const good = {
    delivery: "standard",
    service: "express",
    extras: ["standard"],
  };
  it("renders details as text and rejects disabled choices for every selector", () => {
    expect(initialForm(screen, data)).toEqual({
      delivery: "",
      service: "",
      extras: [],
    });
    expect(advance(screen, data, good)).toEqual({ response: good });
    for (const [key, value] of [
      ["delivery", "sold-out"],
      ["service", "sold-out"],
      ["extras", ["sold-out"]],
    ] as const)
      expect(checkForm(screen, data, { ...good, [key]: value })).toBeTruthy();
    const html = renderToStaticMarkup(
      createElement(FlowPlayer, {
        definition: readDefinition(JSON.stringify(choiceFlow)),
        start: "DETAILS",
        data,
        complete: () => true,
      }),
    );
    expect(html).toContain("Next business day");
    expect(html).toContain("Free");
    expect(html).toContain('<input type="radio" disabled="" required=""');
    expect(html).toContain('<input type="checkbox" disabled=""');
    // A Dropdown lists its options on their own page; a disabled one says so.
    const page = renderToStaticMarkup(
      createElement(OptionList, {
        title: "Delivery",
        choices: data.options as Option[],
        value: "",
        choose: () => {},
      }),
    );
    expect(page).toMatch(/aria-disabled="true"[^>]*>.*Unavailable/);
    const malicious = {
      options: [
        {
          id: "safe",
          title: "<script>alert(1)</script>",
          description: "<b>plain text</b>",
        },
      ],
    };
    const safe = renderToStaticMarkup(
      createElement(FlowPlayer, {
        definition: readDefinition(JSON.stringify(choiceFlow)),
        start: "DETAILS",
        data: malicious,
        complete: () => true,
      }),
    );
    expect(safe).toContain("&lt;script&gt;");
    expect(safe).not.toContain("<script>");
  });
  it("validates every row before a selection, including disabled rows", () => {
    for (const invalid of [
      { description: 42 },
      { description: "x".repeat(301) },
      { metadata: "x".repeat(21) },
      { enabled: "false" },
      { enabled: null },
      { id: "standard" },
      // C1 controls, as the server's `char::is_control` rejects.
      { title: "Sold\u0085out" },
      { image: "unsupported" },
      { "on-select-action": { name: "data_exchange", payload: {} } },
    ]) {
      const rows = structuredClone(data.options) as Record<string, unknown>[];
      Object.assign(rows[2]!, invalid);
      expect(() => initialForm(screen, { options: rows })).toThrow();
    }
    expect(options(screen.layout.children[0]!, data)[2]!.enabled).toBe(false);
  });
});
describe("endpoint routing", () => {
  it("accepts Meta's sample routes and rejects dead ends and cycles", () => {
    const base = JSON.parse(endpointSample) as {
      routing_model: unknown;
      screens: { id: string }[];
    };
    const routed = (routing_model: unknown) => {
      const flow = structuredClone(base);
      flow.routing_model = routing_model;
      for (const id of ["A", "B"])
        flow.screens.push({ ...structuredClone(flow.screens[0]!), id });
      return () => readDefinition(JSON.stringify(flow));
    };
    expect(
      routed({
        DETAILS: ["CONFIRM"],
        A: ["CONFIRM"],
        B: ["CONFIRM"],
        CONFIRM: [],
      }),
    ).not.toThrow();
    // Meta requires every screen in the routing model.
    expect(routed({ DETAILS: ["CONFIRM"], CONFIRM: [] })).toThrow();
    // A route to an unlisted, non-terminal screen never ends at a terminal one.
    expect(routed({ CONFIRM: ["DETAILS"] })).toThrow();
    // Longer cycles are not forward routes.
    expect(
      routed({ DETAILS: ["A"], A: ["B"], B: ["DETAILS"], CONFIRM: [] }),
    ).toThrow();
  });
});
describe("static Flow interpreter", () => {
  it("carries form values through navigation and derives the terminal response", () => {
    const definition = readDefinition(sample),
      first = definition.screens[0]!,
      last = definition.screens[1]!;
    expect(() => advance(first, {}, initialForm(first, {}))).toThrow(
      "required",
    );
    const next = advance(first, {}, { name: "Ana" });
    expect(next).toEqual({ screen: "CONFIRM", data: { name: "Ana" } });
    expect(advance(last, { name: "Ana" }, { confirmed: true })).toEqual({
      response: { name: "Ana", confirmed: true },
    });
    expect(() => advance(last, { name: "Ana" }, { confirmed: false })).toThrow(
      "required",
    );
  });
  it("substitutes literal data without evaluating supplied expressions", () => {
    expect(
      resolve("${data.name}", { name: "${form.secret}" }, { secret: "hidden" }),
    ).toBe("${form.secret}");
    expect(() => resolve("Hello ${data.name}", { name: "Ana" }, {})).toThrow();
    expect(() => resolve("${data.missing}", {}, {})).toThrow("Missing");
  });
  it("rejects unsupported properties, malformed actions, and oversized definitions", () => {
    for (const [property, value] of [
      ["visible", false],
      ["label", "${form.name}"],
      ["type", "Image"],
    ] as const) {
      const definition = readDefinition(sample);
      Reflect.set(
        definition.screens[0]!.layout.children[0]!.children![1]!,
        property,
        value,
      );
      expect(() => readDefinition(JSON.stringify(definition))).toThrow();
    }
    const definition = readDefinition(sample);
    Reflect.set(
      definition.screens[0]!.layout.children[0]!.children![2]!,
      "on-click-action",
      { name: "navigate", payload: {} },
    );
    expect(() => readDefinition(JSON.stringify(definition))).toThrow();
    expect(() => readDefinition(" ".repeat(16385))).toThrow("16 KiB");
  });
  it("shows an error instead of throwing when initial data is unavailable", () => {
    const definition = readDefinition(sample);
    definition.screens[0]!.layout.children[0]!.children![1]!["init-value"] =
      "${data.missing}";
    expect(
      renderToStaticMarkup(
        createElement(FlowPlayer, {
          definition,
          start: "DETAILS",
          complete: () => true,
        }),
      ),
    ).toContain("Missing Flow value");
  });
  it("rejects invalid live action shapes before rendering", () => {
    const value = {
      id: "1",
      name: "Survey",
      mode: "draft",
      token: null,
      header: null,
      footer: null,
      cta: "Open",
      screen: "DETAILS",
      data: {},
      definition: readDefinition(sample),
    };
    expect(isSentFlow(value)).toBe(true);
    Reflect.set(
      value.definition.screens[0]!.layout.children[0]!.children![2]![
        "on-click-action"
      ]!,
      "next",
      null,
    );
    expect(isSentFlow(value)).toBe(false);
  });
});
describe("Flow drafts", () => {
  it("keeps later edits when an earlier save completes and prunes deleted owners", () => {
    const store = createFlowDraftStore(),
      old = { name: "First", categories: ["SURVEY"], json: sample },
      newer = { ...old, name: "Newer" };
    store.set("1:new", old);
    store.set("1:new", newer);
    store.clear("1:new", old);
    expect(store.get("1:new")).toBe(newer);
    store.set("2:flow", old);
    store.prune(new Set(["1"]), new Set());
    expect(store.get("2:flow")).toBeNull();
    expect(store.get("1:new")).toBe(newer);
    store.clear("1:new", newer);
    expect(store.get("1:new")).toBeNull();
  });
});

it("endpoint sample renders data but does not call an endpoint in local preview", async () => {
  const { endpointSample } = await import("./sample");
  const definition = readDefinition(endpointSample),
    first = definition.screens[0]!;
  expect(definition.data_api_version).toBe("3.0");
  expect(initialForm(first, { name: "Ana" })).toEqual({ name: "Ana" });
  expect(() => advance(first, { name: "Ana" }, { name: "Ana" })).toThrow(
    "simulator",
  );
});

describe("optional text answers", () => {
  const screen = readDefinition(
    JSON.stringify({
      version: "7.3",
      screens: [
        {
          id: "NOTE",
          terminal: true,
          layout: {
            type: "SingleColumnLayout",
            children: [
              {
                type: "TextInput",
                name: "note",
                label: "Note",
                "min-chars": 3,
                "max-chars": 5,
              },
              {
                type: "Footer",
                label: "Done",
                "on-click-action": {
                  name: "complete",
                  payload: { note: "${form.note}" },
                },
              },
            ],
          },
        },
      ],
    }),
  ).screens[0]!;
  it("leaves a blank optional field unanswered, as the server does", () => {
    expect(checkForm(screen, {}, { note: " " })).toBeNull();
    expect(checkForm(screen, {}, { note: "      " })).toMatch(/length/);
    expect(checkForm(screen, {}, { note: "ab" })).toMatch(/length/);
  });
});

it("text bound to empty data shows nothing, as on WhatsApp", () => {
  const caption = { type: "TextCaption", text: "${data.email}" };
  expect(label(caption, { email: "" }, {})).toBe("");
  expect(() =>
    label({ type: "TextCaption", text: "" }, { email: "" }, {}),
  ).toThrow();
  expect(() =>
    label({ type: "TextInput", label: "${data.email}" }, { email: "" }, {}),
  ).toThrow();
});
