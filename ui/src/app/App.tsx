import { FlowDraftProvider } from "../features/flows/drafts";
import { CredentialProvider } from "../state/credentials";
import { BrowserRouter, useLocation, useNavigationType } from "react-router";
import { useEffect } from "react";
import { TemplateDraftProvider } from "../features/templates/drafts";
import { LiveProvider, useLive } from "../state/LiveProvider";
import { Layout } from "./Layout";
import { Portal } from "./Portal";
import { Simulator } from "../features/simulator/SimulatorPage";
import { UserChat } from "../features/simulator/UserChat";
import { useRoute, Link } from "./router";
import { EmptyState } from "../components/ui/Primitives";
/** Start each newly visited page at the top. Back/forward and in-place URL updates keep the position. */
function useScrollReset() {
  const { pathname, search } = useLocation();
  const navigation = useNavigationType();
  useEffect(() => {
    if (navigation === "PUSH") window.scrollTo(0, 0);
  }, [pathname, search, navigation]);
}
function Workspace() {
  useScrollReset();
  const route = useRoute();
  const { model, status } = useLive();
  // A single-user chat link is its own small app, without the portal or simulator chrome.
  if (route.surface === "user" && !route.invalid)
    return <UserChat route={route} model={model} status={status} />;
  return (
    <Layout route={route}>
      {route.invalid ? (
        <EmptyState title="Page unavailable">
          <Link
            className="ui-button ui-button--primary"
            href="/portal/accounts"
          >
            Open accounts
          </Link>
        </EmptyState>
      ) : route.surface === "simulator" ? (
        <Simulator
          model={model}
          connected={status === "live"}
          initialWabaId={route.waba}
        />
      ) : (
        <Portal
          model={model}
          connected={status === "live"}
          page={route.page}
          wabaId={route.waba}
        />
      )}
    </Layout>
  );
}
export default function App() {
  return (
    <BrowserRouter>
      <LiveProvider>
        <CredentialProvider>
          <TemplateDraftProvider>
            <FlowDraftProvider>
              <Workspace />
            </FlowDraftProvider>
          </TemplateDraftProvider>
        </CredentialProvider>
      </LiveProvider>
    </BrowserRouter>
  );
}
