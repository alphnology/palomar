import {
  createContext,
  useContext,
  useEffect,
  useState,
  useSyncExternalStore,
} from "react";
import type { ReactNode } from "react";
import { useLive } from "../../state/LiveProvider";
export interface FlowDraft {
  endpoint?: string;
  name: string;
  categories: string[];
  json: string | null;
}
export function createFlowDraftStore() {
  const values = new Map<string, FlowDraft>();
  const listeners = new Set<() => void>();
  const notify = () => listeners.forEach((f) => f());
  return {
    get: (key: string) => values.get(key) ?? null,
    set: (key: string, value: FlowDraft | null) => {
      if (value && new TextEncoder().encode(value.json ?? "").length > 262144)
        return;
      values.delete(key);
      if (value) values.set(key, value);
      const oldest = values.keys().next().value;
      if (values.size > 64 && oldest !== undefined) values.delete(oldest);
      notify();
    },
    clear: (key: string, expected: FlowDraft | null) => {
      if ((values.get(key) ?? null) !== expected) return;
      values.delete(key);
      notify();
    },
    subscribe: (fn: () => void) => {
      listeners.add(fn);
      return () => {
        listeners.delete(fn);
      };
    },
    prune: (wabas: Set<string>, flows: Set<string>) => {
      for (const key of values.keys()) {
        const [waba, id] = key.split(":");
        if (!wabas.has(waba!) || (id !== "new" && !flows.has(id!)))
          values.delete(key);
      }
      notify();
    },
  };
}
const Context = createContext<ReturnType<typeof createFlowDraftStore> | null>(
  null,
);
export function FlowDraftProvider({ children }: { children: ReactNode }) {
  const { model } = useLive();
  const [store] = useState(createFlowDraftStore);
  useEffect(() => {
    const data = model.snapshot?.data;
    if (data)
      store.prune(
        new Set(Object.keys(data.wabas)),
        new Set(Object.keys(data.flows ?? {})),
      );
  }, [store, model.snapshot?.data.wabas, model.snapshot?.data.flows]);
  return <Context value={store}>{children}</Context>;
}
export function useFlowDraft(waba: string, id: string) {
  const context = useContext(Context);
  const [local] = useState(createFlowDraftStore);
  const store = context ?? local;
  const key = `${waba}:${id}`;
  const draft = useSyncExternalStore(
    store.subscribe,
    () => store.get(key),
    () => null,
  );
  return [
    draft,
    (value: FlowDraft | null) => store.set(key, value),
    () => store.clear(key, draft),
  ] as const;
}
