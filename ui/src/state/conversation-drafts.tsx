// Ephemeral, bounded drafts survive focus/account navigation without entering snapshots or storage.
import {
  createContext,
  useContext,
  useEffect,
  useMemo,
  useState,
  useSyncExternalStore,
} from "react";
import type { ReactNode } from "react";
import type { Snapshot } from "../lib/protocol";
export interface ConversationDraft {
  body: string;
  reply: { phone: string; id: string } | null;
}
export function createDraftStore() {
  const drafts = new Map<string, ConversationDraft>();
  const listeners = new Set<() => void>();
  const notify = () => listeners.forEach((listener) => listener());
  const set = (key: string, value: ConversationDraft) => {
    if (value.body.length > 4096) return;
    drafts.delete(key);
    drafts.set(key, value);
    const oldest = drafts.keys().next().value;
    if (drafts.size > 128 && oldest !== undefined) drafts.delete(oldest);
    notify();
  };
  return {
    get: (key: string) => drafts.get(key),
    set,
    clearIfCurrent: (key: string, expected: ConversationDraft | undefined) => {
      if (drafts.get(key) !== expected) return false;
      set(key, { body: "", reply: null });
      return true;
    },
    subscribe: (listener: () => void) => {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
    prune: (phones: Set<string>, users: Set<string>) => {
      let changed = false;
      for (const key of drafts.keys()) {
        const [phone, user] = key.split(":");
        if (!phones.has(phone ?? "") || !users.has(user ?? "")) {
          drafts.delete(key);
          changed = true;
        }
      }
      if (changed) notify();
    },
  };
}
const Context = createContext<ReturnType<typeof createDraftStore> | null>(null);
export function ConversationDraftProvider({
  state,
  children,
}: {
  state: Snapshot | null;
  children: ReactNode;
}) {
  const [store] = useState(createDraftStore);
  useEffect(() => {
    if (state)
      store.prune(
        new Set(Object.keys(state.data.phone_numbers)),
        new Set(Object.keys(state.data.sessions)),
      );
  }, [store, state?.data.phone_numbers, state?.data.sessions]);
  return <Context value={store}>{children}</Context>;
}
export function useConversationDraft(
  phone: string,
  user: string,
  prefill: string,
) {
  const context = useContext(Context);
  const [local] = useState(createDraftStore);
  const store = context ?? local;
  const key = `${phone}:${user}`;
  const initial = useMemo<ConversationDraft>(
    () => ({ body: prefill, reply: null }),
    [key, prefill],
  );
  const draft = useSyncExternalStore(
    store.subscribe,
    () => store.get(key) ?? initial,
    () => initial,
  );
  const update = (patch: Partial<ConversationDraft>) =>
    store.set(key, { ...(store.get(key) ?? initial), ...patch });
  const expected = store.get(key);
  return [draft, update, () => store.clearIfCurrent(key, expected)] as const;
}
