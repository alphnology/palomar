import { expect, it } from "vitest";
import { snapshot } from "../test/fixtures";
import { accountSnapshot, accountModel } from "./accounts";
import { initialModel, applyEvent } from "./model";
import { parseEvent } from "../lib/protocol";
import type { Snapshot, Template, Flow } from "../lib/protocol";
const a = "1000000000000101",
  b = "2000000000000001",
  phoneB = "2000000000000002";
function twoAccounts(): Snapshot {
  const originalPhone = snapshot.data.phone_numbers["1000000000000201"]!;
  const template: Template = {
    waba_id: a,
    id: "2000000000000010",
    name: "same_name",
    language: "en_US",
    category: "UTILITY",
    parameter_format: "POSITIONAL",
    status: "APPROVED",
    components: [{ type: "BODY", text: "Alpha" }],
    rejected_reason: null,
  };
  return {
    ...snapshot,
    data: {
      ...snapshot.data,
      wabas: {
        ...snapshot.data.wabas,
        [b]: {
          id: b,
          business_id: "1000000000000000",
          name: "Beta",
          catalog_id: null,
        },
      },
      phone_numbers: {
        ...snapshot.data.phone_numbers,
        [phoneB]: {
          ...originalPhone,
          id: phoneB,
          waba_id: b,
          verified_name: "Beta phone",
        },
      },
      templates: {
        [template.id]: template,
        "2000000000000011": {
          ...template,
          id: "2000000000000011",
          waba_id: b,
          components: [{ type: "BODY", text: "Beta" }],
        },
      },
      subscriptions: {
        ...snapshot.data.subscriptions,
        bindings: [
          {
            app_id: snapshot.data.app_id,
            waba_id: a,
            callback: "https://a.test",
            subscribed: true,
          },
          {
            app_id: snapshot.data.app_id,
            waba_id: b,
            callback: "https://b.test",
            subscribed: false,
          },
        ],
      },
    },
  };
}
it("derives resources and callback activation from explicit owners without mutating shared state", () => {
  const state = twoAccounts();
  const alpha = accountSnapshot(state, a)!;
  const beta = accountSnapshot(state, b)!;
  expect(Object.keys(alpha.data.phone_numbers)).toEqual(["1000000000000201"]);
  expect(Object.keys(beta.data.phone_numbers)).toEqual([phoneB]);
  expect(Object.values(alpha.data.templates)[0]!.components).toEqual([
    { type: "BODY", text: "Alpha" },
  ]);
  expect(Object.values(beta.data.templates)[0]!.components).toEqual([
    { type: "BODY", text: "Beta" },
  ]);
  expect(beta.data.subscriptions.waba_callback).toBe("https://b.test");
  expect(beta.data.subscriptions.subscribed).toBe(false);
  expect(alpha.data.subscriptions.subscribed).toBe(true);
  expect(Object.keys(state.data.phone_numbers)).toHaveLength(2);
  expect(state.data.waba_id).toBe(a);
  expect(accountSnapshot(state, "missing")).toBeNull();
});
it("retains other accounts when a WABA update arrives and closes missing account views", () => {
  let model = { ...initialModel, snapshot: twoAccounts() };
  model = applyEvent(
    model,
    parseEvent(
      JSON.stringify({
        id: 1,
        type: "waba_changed",
        data: { ...model.snapshot.data.wabas[b], name: "Renamed Beta" },
      }),
    ),
  ) as typeof model;
  expect(accountSnapshot(model.snapshot, a)?.data.wabas[a]?.name).toBe(
    snapshot.data.wabas[a]?.name,
  );
  expect(accountSnapshot(model.snapshot, b)?.data.wabas[b]?.name).toBe(
    "Renamed Beta",
  );
  model = applyEvent(
    model,
    parseEvent(JSON.stringify({ id: 2, type: "waba_deleted", data: b })),
  ) as typeof model;
  expect(accountSnapshot(model.snapshot, b)).toBeNull();
  expect(accountSnapshot(model.snapshot, a)).not.toBeNull();
});
it("shows only requests that the server attributes to the chosen account", () => {
  const model = {
    ...initialModel,
    snapshot: twoAccounts(),
    requests: [
      {
        id: "a",
        method: "GET",
        route: "/{version}/{id}",
        status: 200,
        waba_id: a,
      },
      {
        id: "b",
        method: "GET",
        route: "/{version}/{id}",
        status: 200,
        waba_id: b,
      },
      {
        id: "global",
        method: "POST",
        route: "/_palomar/reset",
        status: 200,
        waba_id: null,
      },
    ],
  };
  expect(accountModel(model, b).requests.map((request) => request.id)).toEqual([
    "b",
  ]);
});

it("applies business events without changing WABA ownership or the active account", () => {
  let model = { ...initialModel, snapshot: twoAccounts() };
  const business = { id: "2000000000000100", name: "Second business" };
  for (const [id, value] of [
    [1, business],
    [2, { ...business, name: "Renamed" }],
  ] as const) {
    model = applyEvent(
      model,
      parseEvent(JSON.stringify({ id, type: "business_changed", data: value })),
    ) as typeof model;
  }
  expect(model.snapshot.data.businesses[business.id]?.name).toBe("Renamed");
  expect(model.snapshot.data.wabas[b]?.business_id).toBe("1000000000000000");
  expect(accountSnapshot(model.snapshot, a)).not.toBeNull();
  model = applyEvent(
    model,
    parseEvent(
      JSON.stringify({ id: 3, type: "business_deleted", data: business.id }),
    ),
  ) as typeof model;
  expect(model.snapshot.data.businesses[business.id]).toBeUndefined();
  expect(Object.keys(model.snapshot.data.wabas)).toHaveLength(2);
  expect(() =>
    parseEvent(
      JSON.stringify({
        id: 4,
        type: "business_changed",
        data: { id: business.id, name: 42 },
      }),
    ),
  ).toThrow();
});

it("scopes Flow live updates and deletions to their owning account", () => {
  const flow: Flow = {
    id: "2000000000000090",
    waba_id: a,
    name: "Survey",
    categories: ["SURVEY"],
    status: "DRAFT",
    asset_bytes: null,
    asset_revision: 0,
    validation_errors: [],
    updated_at: 1700000000,
  };
  let model: ReturnType<typeof applyEvent> = {
    ...initialModel,
    snapshot: twoAccounts(),
  };
  const changed = { id: 1, type: "flow_changed", data: flow };
  model = applyEvent(model, parseEvent(JSON.stringify(changed)));
  expect(accountSnapshot(model.snapshot, a)?.data.flows?.[flow.id]).toEqual(
    flow,
  );
  expect(accountSnapshot(model.snapshot, b)?.data.flows).toEqual({});
  expect(() =>
    parseEvent(
      JSON.stringify({ ...changed, data: { ...flow, status: "UNKNOWN" } }),
    ),
  ).toThrow();
  model = applyEvent(
    model,
    parseEvent(
      JSON.stringify({
        id: 2,
        type: "flow_changed",
        data: { ...flow, status: "PUBLISHED" },
      }),
    ),
  );
  expect(model.snapshot?.data.flows?.[flow.id]?.status).toBe("PUBLISHED");
  model = applyEvent(
    model,
    parseEvent(JSON.stringify({ id: 3, type: "flow_deleted", data: flow.id })),
  );
  expect(model.snapshot?.data.flows).toEqual({});
});
