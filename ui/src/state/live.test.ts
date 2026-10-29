import { afterEach, describe, expect, it, vi } from "vitest";
import { snapshot } from "../test/fixtures";
import { connectLive } from "./live";
import type { EventSourceLike } from "./live";

class FakeSource implements EventSourceLike {
  readyState = 1;
  onopen: EventSourceLike["onopen"] = null;
  onerror: EventSourceLike["onerror"] = null;
  onmessage: EventSourceLike["onmessage"] = null;
  close = vi.fn();
}
afterEach(() => vi.useRealTimers());
describe("live connection lifecycle", () => {
  it("reports native reconnects without creating another active connection", () => {
    const source = new FakeSource();
    const factory = vi.fn(() => source);
    const status = vi.fn();
    const dispose = connectLive(vi.fn(), status, vi.fn(), factory);
    source.onopen?.(new Event("open"));
    source.onerror?.(new Event("error"));
    expect(status.mock.calls.map(([value]) => value)).toEqual([
      "connecting",
      "syncing",
      "reconnecting",
    ]);
    expect(factory).toHaveBeenCalledTimes(1);
    dispose();
    expect(source.close).toHaveBeenCalledTimes(1);
  });
  it("reopens after invalid data and cancels pending recovery on unmount", () => {
    vi.useFakeTimers();
    const source = new FakeSource();
    const factory = vi.fn(() => source);
    const issue = vi.fn();
    const dispose = connectLive(vi.fn(), vi.fn(), issue, factory);
    source.onmessage?.(new MessageEvent("message", { data: "{}" }));
    expect(source.close).toHaveBeenCalledTimes(1);
    expect(issue).toHaveBeenCalled();
    dispose();
    vi.runAllTimers();
    expect(factory).toHaveBeenCalledTimes(1);
  });
  it("does not dispatch late events after cleanup", () => {
    const source = new FakeSource();
    const dispatch = vi.fn();
    const dispose = connectLive(dispatch, vi.fn(), vi.fn(), () => source);
    dispose();
    source.onmessage?.(new MessageEvent("message", { data: "{}" }));
    expect(dispatch).not.toHaveBeenCalled();
  });
  it("retries a permanently closed connection and ignores callbacks from the old source", () => {
    vi.useFakeTimers();
    const first = new FakeSource();
    first.readyState = 2;
    const second = new FakeSource();
    const factory = vi
      .fn()
      .mockReturnValueOnce(first)
      .mockReturnValueOnce(second);
    const status = vi.fn();
    const dispose = connectLive(vi.fn(), status, vi.fn(), factory);
    const staleOpen = first.onopen;
    first.onerror?.(new Event("error"));
    expect(first.close).toHaveBeenCalledTimes(1);
    vi.advanceTimersByTime(1500);
    expect(factory).toHaveBeenCalledTimes(2);
    const count = status.mock.calls.length;
    staleOpen?.(new Event("open"));
    expect(status).toHaveBeenCalledTimes(count);
    dispose();
    expect(second.close).toHaveBeenCalledTimes(1);
  });
});

it("backs off incompatible events and stops until an explicit new connection", () => {
  vi.useFakeTimers();
  const sources: FakeSource[] = [];
  const factory = vi.fn(() => {
    const source = new FakeSource();
    sources.push(source);
    return source;
  });
  const status = vi.fn();
  const dispose = connectLive(vi.fn(), status, vi.fn(), factory);
  sources[0]!.onmessage?.(new MessageEvent("message", { data: "{}" }));
  vi.advanceTimersByTime(2999);
  expect(factory).toHaveBeenCalledTimes(1);
  vi.advanceTimersByTime(1);
  sources[1]!.onmessage?.(new MessageEvent("message", { data: "{}" }));
  vi.advanceTimersByTime(6000);
  sources[2]!.onmessage?.(new MessageEvent("message", { data: "{}" }));
  expect(status).toHaveBeenLastCalledWith("incompatible");
  vi.runAllTimers();
  expect(factory).toHaveBeenCalledTimes(3);
  dispose();
});
it("resets the failure streak only after a valid authoritative snapshot", () => {
  vi.useFakeTimers();
  const sources: FakeSource[] = [];
  const factory = () => {
    const source = new FakeSource();
    sources.push(source);
    return source;
  };
  const status = vi.fn();
  const dispose = connectLive(vi.fn(), status, vi.fn(), factory);
  sources[0]!.onmessage?.(new MessageEvent("message", { data: "{}" }));
  vi.advanceTimersByTime(3000);
  sources[1]!.onmessage?.(
    new MessageEvent("message", {
      data: JSON.stringify({
        id: 1,
        type: "snapshot",
        data: { state: snapshot, missed_events: 0 },
      }),
    }),
  );
  expect(status).toHaveBeenLastCalledWith("live");
  sources[1]!.onmessage?.(new MessageEvent("message", { data: "{}" }));
  vi.advanceTimersByTime(3000);
  expect(sources).toHaveLength(3);
  dispose();
});

it("caps fatal handshake backoff without confusing network errors with protocol incompatibility", () => {
  vi.useFakeTimers();
  const sources: FakeSource[] = [];
  const factory = () => {
    const source = new FakeSource();
    source.readyState = 2;
    sources.push(source);
    return source;
  };
  const status = vi.fn();
  const dispose = connectLive(vi.fn(), status, vi.fn(), factory);
  for (const delay of [1500, 3000, 6000, 12000, 24000, 30000, 30000]) {
    const count = sources.length;
    sources.at(-1)!.onerror?.(new Event("error"));
    vi.advanceTimersByTime(delay - 1);
    expect(sources).toHaveLength(count);
    vi.advanceTimersByTime(1);
    expect(sources).toHaveLength(count + 1);
  }
  expect(status.mock.calls.some(([value]) => value === "incompatible")).toBe(
    false,
  );
  dispose();
});
