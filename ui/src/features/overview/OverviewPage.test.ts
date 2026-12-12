import { expect, it } from "vitest";
import { recentActivity } from "./OverviewPage";
import type { Call, Message } from "../../protocol";

const message = (id: string, timestamp: number) =>
  ({ id, timestamp: String(timestamp) }) as Message;
const call = (id: string, created_at: number, end_time?: number): Call => ({
  id,
  phone_number_id: "1000000000000201",
  wa_id: "15551230001",
  direction: "USER_INITIATED",
  state: end_time ? "ended" : "ringing",
  created_at,
  end_time,
});

it("merges messages and calls, newest first, by when each last changed", () => {
  const items = recentActivity(
    [message("wamid.1", 100), message("wamid.2", 300)],
    [call("wacid.1", 50, 400), call("wacid.2", 200)],
  );
  expect(
    items.map((item) =>
      item.kind === "call" ? item.call.id : item.message.id,
    ),
  ).toEqual(["wacid.1", "wamid.2", "wacid.2", "wamid.1"]);
});

it("keeps at most eight entries", () => {
  const messages = Array.from({ length: 10 }, (_, index) =>
    message(`wamid.${index}`, index),
  );
  expect(recentActivity(messages, [call("wacid.1", 1)])).toHaveLength(8);
});
