import { createElement } from "react";
import { describe, it, expect } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { FlowPlayer } from "./FlowPlayer";
import { sample } from "./sample";
import { readDefinition, initialForm, advance, resolve } from "./runtime";
import { createFlowDraftStore } from "./drafts";
import { isSentFlow } from "../../lib/protocol/flows";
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
