// Session memory only: a shared default with explicit WABA overrides; no browser storage or wire state.
import { createContext, useContext, useEffect, useState } from "react";
import type { ReactNode } from "react";
import { useLive } from "./LiveProvider";
interface Credentials {
  base: string;
  accounts: Record<string, string>;
  setBase: (value: string) => void;
  setAccount: (id: string, value: string) => void;
}
const Context = createContext<Credentials | null>(null);
export function CredentialProvider({ children }: { children: ReactNode }) {
  const [base, setBase] = useState("EMULATOR_TOKEN");
  const [accounts, setAccounts] = useState<Record<string, string>>({});
  const { model } = useLive();
  useEffect(() => {
    setBase((value) => (value.startsWith("palomar_scoped_") ? "" : value));
    setAccounts((values) =>
      Object.fromEntries(
        Object.entries(values).map(([key, value]) => [
          key,
          value.startsWith("palomar_scoped_") ? "" : value,
        ]),
      ),
    );
  }, [model.resetVersion]);
  useEffect(() => {
    const wabas = model.snapshot?.data.wabas;
    if (wabas)
      setAccounts((values) =>
        Object.fromEntries(
          Object.entries(values).filter(([id]) => !!wabas[id]),
        ),
      );
  }, [model.snapshot?.data.wabas]);
  return (
    <Context
      value={{
        base,
        accounts,
        setBase,
        setAccount: (id, value) =>
          setAccounts((values) => ({ ...values, [id]: value })),
      }}
    >
      {children}
    </Context>
  );
}
export function useCredential(waba?: string, initial = "EMULATOR_TOKEN") {
  const context = useContext(Context);
  const [local, setLocal] = useState(initial);
  if (!context) return [local, setLocal] as const;
  return [
    waba ? (context.accounts[waba] ?? context.base) : context.base,
    (value: string) =>
      waba ? context.setAccount(waba, value) : context.setBase(value),
  ] as const;
}
/** The instance-wide default token, set under Settings. */
export function useDefaultToken(): string {
  return useContext(Context)?.base ?? "EMULATOR_TOKEN";
}
export function DefaultCredential() {
  const [token, setToken] = useCredential();
  return (
    <section className="panel quick-send">
      <h2>Client access token</h2>
      <label>
        Default Graph access token
        <input
          type="password"
          autoComplete="off"
          value={token}
          onChange={(event) => setToken(event.target.value)}
        />
      </label>
      <p className="muted">
        Kept only in this browser session. Account forms share an explicit
        override; changing an override never grants access to another WABA.
        Issued tokens must be replaced after reset or restart.
      </p>
    </section>
  );
}
