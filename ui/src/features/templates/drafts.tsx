// Drafts are private UI memory, keyed by account/resource and bounded independently of live history.
import {
  createContext,
  useContext,
  useEffect,
  useState,
  useSyncExternalStore,
} from "react";
import type { ReactNode } from "react";
import type { Fields } from "./form";
import { useLive } from "../../state/LiveProvider";
export function createTemplateDraftStore() {
  const values = new Map<string, Fields>();
  const listeners = new Set<() => void>();
  const notify = () => listeners.forEach((listener) => listener());
  return {
    get: (key: string) => values.get(key) ?? null,
    set: (key: string, value: Fields | null) => {
      if (value && Object.values(value).some((field) => field.length > 32768))
        return;
      values.delete(key);
      if (value) values.set(key, value);
      const oldest = values.keys().next().value;
      if (values.size > 128 && oldest !== undefined) values.delete(oldest);
      notify();
    },
    clearIfCurrent: (key: string, expected: Fields | null) => {
      if ((values.get(key) ?? null) !== expected) return false;
      values.delete(key);
      notify();
      return true;
    },
    subscribe: (listener: () => void) => {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
    prune: (wabas: Set<string>, templates: Set<string>) => {
      let changed = false;
      for (const key of values.keys()) {
        const [waba, id] = key.split(":");
        if (
          !wabas.has(waba ?? "") ||
          (id !== "new" && !templates.has(id ?? ""))
        ) {
          values.delete(key);
          changed = true;
        }
      }
      if (changed) notify();
    },
  };
}
const Context = createContext<ReturnType<
  typeof createTemplateDraftStore
> | null>(null);
export function TemplateDraftProvider({ children }: { children: ReactNode }) {
  const { model } = useLive();
  const [store] = useState(createTemplateDraftStore);
  const state = model.snapshot;
  useEffect(() => {
    if (state)
      store.prune(
        new Set(Object.keys(state.data.wabas)),
        new Set(Object.keys(state.data.templates)),
      );
  }, [store, state?.data.wabas, state?.data.templates]);
  return <Context value={store}>{children}</Context>;
}
export function useTemplateDraft(waba: string, template: string) {
  const context = useContext(Context);
  const [local] = useState(createTemplateDraftStore);
  const store = context ?? local;
  const key = `${waba}:${template}`;
  const value = useSyncExternalStore(
    store.subscribe,
    () => store.get(key),
    () => null,
  );
  return [
    value,
    (value: Fields | null | ((current: Fields | null) => Fields | null)) =>
      store.set(
        key,
        typeof value === "function" ? value(store.get(key)) : value,
      ),
    () => store.clearIfCurrent(key, value),
  ] as const;
}
