import { expect, it } from "vitest";
import {
  MESSAGE_CAPACITY,
  appendMessage,
  applyEvent,
  initialModel,
} from "./model";
import type { Call, Message } from "../lib/protocol/types";
import { snapshot } from "../test/fixtures";

const message = (id: number, status: Message["status"]): Message => ({
  id: `wamid.${id}`,
  phone_number_id: "1000000000000201",
  wa_id: "15551230001",
  direction: "inbound",
  body: `Message ${id}`,
  status,
  timestamp: "1700000000",
  callback_data: null,
  reply_to: null,
  error: null,
});

it.each(["played", "failed"] as const)(
  "evicts %s history while preserving pending messages",
  (status) => {
    const full = Array.from({ length: MESSAGE_CAPACITY }, (_, index) =>
      message(index, index === 1 ? status : "sent"),
    );
    const next = appendMessage(full, message(MESSAGE_CAPACITY, "accepted"));
    expect(next[0]!.id).toBe("wamid.0");
    expect(next.some((entry) => entry.id === "wamid.1")).toBe(false);
  },
);

it("drops the oldest settled message when history is full, like the server", () => {
  const full = Array.from({ length: MESSAGE_CAPACITY }, (_, index) =>
    message(index, index === 0 ? "sent" : "delivered"),
  );
  const next = appendMessage(full, message(MESSAGE_CAPACITY, "delivered"));
  expect(next).toHaveLength(MESSAGE_CAPACITY);
  expect(next[0]!.id).toBe("wamid.0");
  expect(next.some((retained) => retained.id === "wamid.1")).toBe(false);
  expect(next.at(-1)!.id).toBe(`wamid.${MESSAGE_CAPACITY}`);
  expect(appendMessage([], message(1, "accepted"))).toHaveLength(1);
});

it("pins incoming and pending reaction targets, then releases them after settlement", () => {
  const full = Array.from({ length: MESSAGE_CAPACITY }, (_, index) =>
    message(index, "delivered"),
  );
  const reaction: Message = {
    ...message(MESSAGE_CAPACITY, "accepted"),
    direction: "outbound",
    rich: { type: "reaction", data: { message_id: "wamid.0", emoji: "👍" } },
  };
  const accepted = appendMessage(full, reaction);
  expect(accepted[0]!.id).toBe("wamid.0");
  expect(accepted.some((entry) => entry.id === "wamid.1")).toBe(false);
  for (const status of ["accepted", "sent"] as const) {
    const pending = accepted.map((entry) =>
      entry.id === reaction.id ? { ...entry, status } : entry,
    );
    const next = appendMessage(
      pending,
      message(MESSAGE_CAPACITY + 1, "delivered"),
    );
    expect(next).toHaveLength(MESSAGE_CAPACITY);
    expect(next[0]!.id).toBe("wamid.0");
    expect(next.some((entry) => entry.id === "wamid.2")).toBe(false);
  }
  for (const status of ["delivered", "failed"] as const) {
    const settled = accepted.map((entry) =>
      entry.id === reaction.id ? { ...entry, status } : entry,
    );
    const next = appendMessage(
      settled,
      message(MESSAGE_CAPACITY + 1, "delivered"),
    );
    expect(next.some((entry) => entry.id === "wamid.0")).toBe(false);
  }
});

it("refreshes typing without duplicates and clears only the named conversation", async () => {
  const { applyEvent, initialModel } = await import("./model");
  const { snapshot } = await import("../test/fixtures");
  let model: import("./model").LiveModel = { ...initialModel, snapshot };
  const event = (id: number, wa_id: string, active: boolean) => ({
    id,
    type: "typing_changed" as const,
    data: { phone_number_id: "1000000000000201", wa_id, active },
  });
  model = applyEvent(model, event(1, "15551230001", true));
  model = applyEvent(model, event(2, "15551230001", true));
  model = applyEvent(model, event(3, "15551230002", true));
  expect(model.snapshot?.data.typing).toHaveLength(2);
  model = applyEvent(model, event(4, "15551230001", false));
  expect(model.snapshot?.data.typing?.map((entry) => entry.wa_id)).toEqual([
    "15551230002",
  ]);
});

it("replaces a changed call and evicts the oldest ended calls past capacity", () => {
  let model: import("./model").LiveModel = { ...initialModel, snapshot };
  const event = (id: number, call: string, state: Call["state"]) => ({
    id,
    type: "call_changed" as const,
    data: {
      id: call,
      phone_number_id: "1000000000000201",
      wa_id: "15551230001",
      direction: "USER_INITIATED" as const,
      state,
      created_at: 1_700_000_000,
    },
  });
  model = applyEvent(model, event(1, "wacid.live", "ringing"));
  model = applyEvent(model, event(2, "wacid.live", "ongoing"));
  expect(model.snapshot?.data.calls).toEqual([
    expect.objectContaining({ id: "wacid.live", state: "ongoing" }),
  ]);
  for (let index = 0; index < 100; index += 1)
    model = applyEvent(model, event(3 + index, `wacid.${index}`, "ended"));
  const calls = model.snapshot?.data.calls ?? [];
  expect(calls).toHaveLength(100);
  expect(calls[0]?.id).toBe("wacid.live");
  expect(calls.some((call) => call.id === "wacid.0")).toBe(false);
});
