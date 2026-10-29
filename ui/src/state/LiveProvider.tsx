import { ConversationDraftProvider } from "./conversation-drafts";
import {
  createContext,
  useContext,
  useEffect,
  useReducer,
  useState,
} from "react";
import type { ReactNode } from "react";
import { applyEvent, initialModel } from "./model";
import type { LiveModel } from "./model";
import { connectLive } from "./live";
import type { ConnectionStatus } from "./live";
interface Live {
  model: LiveModel;
  status: ConnectionStatus;
  issue: string | null;
  retry: () => void;
}
const Context = createContext<Live>({
  model: initialModel,
  status: "connecting",
  issue: null,
  retry: () => {},
});
export function LiveProvider({ children }: { children: ReactNode }) {
  const [revision, setRevision] = useState(0);
  const [model, dispatch] = useReducer(applyEvent, initialModel);
  const [status, setStatus] = useState<ConnectionStatus>("connecting");
  const [issue, setIssue] = useState<string | null>(null);
  useEffect(() => connectLive(dispatch, setStatus, setIssue), [revision]);
  return (
    <Context
      value={{
        model,
        status,
        issue,
        retry: () => {
          setIssue(null);
          setRevision((value) => value + 1);
        },
      }}
    >
      <ConversationDraftProvider state={model.snapshot}>
        {children}
      </ConversationDraftProvider>
    </Context>
  );
}
export function useLive() {
  return useContext(Context);
}
