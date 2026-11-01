import { FlowDraftProvider } from "../features/flows/drafts";
import { CredentialProvider } from "../state/credentials";
import { BrowserRouter } from "react-router";
import { TemplateDraftProvider } from "../features/templates/drafts";
import { LiveProvider, useLive } from "../state/LiveProvider";
import { Layout } from "./Layout";
import { Portal } from "./Portal";
import { Simulator } from "../features/simulator/SimulatorPage";
import { useRoute, Link } from "./router";
import { EmptyState } from "../components/ui/Primitives";
function Workspace() {
  const route = useRoute();
  const { model, status } = useLive();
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
