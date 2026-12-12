import { useEffect, useMemo, useReducer } from "react";
import { readJson, request } from "../../lib/api/client";
import { failure } from "../../lib/api/messages";
import type { Message } from "../../protocol";

interface Report {
  controller: AbortController;
  status: "pending" | "done" | "error";
  error?: string;
}

export function canReportPlayback(message: Message): boolean {
  return (
    message.direction === "outbound" &&
    message.media?.kind === "audio" &&
    message.media.voice === true &&
    (message.status === "delivered" || message.status === "read")
  );
}

/** Reports belong to one conversation/history, independently of preview mounting. */
export function useVoicePlayback(
  phone: string,
  user: string,
  history: string,
  enabled: boolean,
  messages: Message[],
) {
  const scope = useMemo(
    () => ({ records: new Map<string, Report>(), active: true }),
    [phone, user, history],
  );
  const [, refresh] = useReducer((version: number) => version + 1, 0);
  useEffect(() => {
    scope.active = true;
    return () => {
      scope.active = false;
      for (const record of scope.records.values()) record.controller.abort();
      scope.records.clear();
    };
  }, [scope]);
  useEffect(() => {
    const retained = new Set(messages.map((message) => message.id));
    for (const [id, record] of scope.records) {
      if (!retained.has(id)) {
        record.controller.abort();
        scope.records.delete(id);
      }
    }
  }, [scope, messages]);

  async function report(message: Message, retry = false) {
    if (
      !scope.active ||
      !enabled ||
      !canReportPlayback(message) ||
      message.phone_number_id !== phone ||
      message.wa_id !== user
    )
      return;
    const previous = scope.records.get(message.id);
    if (previous && (!retry || previous.status !== "error")) return;
    const record: Report = {
      controller: new AbortController(),
      status: "pending",
    };
    scope.records.set(message.id, record);
    refresh();
    try {
      const result = await readJson(
        await request(`/_palomar/sessions/${encodeURIComponent(user)}/play`, {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({
            phone_number_id: phone,
            message_id: message.id,
          }),
          signal: record.controller.signal,
        }),
      );
      if (
        typeof result !== "object" ||
        result === null ||
        !("success" in result) ||
        result.success !== true ||
        !("played" in result) ||
        typeof result.played !== "boolean"
      ) {
        throw new Error("The emulator returned an invalid playback response.");
      }
      if (scope.active && scope.records.get(message.id) === record)
        record.status = "done";
    } catch (error) {
      if (scope.active && scope.records.get(message.id) === record) {
        record.status = "error";
        record.error = failure(error);
      }
    } finally {
      if (scope.active && scope.records.get(message.id) === record) refresh();
    }
  }
  return {
    report,
    error: (id: string) => scope.records.get(id)?.error,
  };
}
