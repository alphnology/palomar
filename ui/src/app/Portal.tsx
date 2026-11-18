import { WebhookFields } from "../features/webhooks/WebhookFields";
import { DefaultCredential } from "../state/credentials";
import { CredentialsPanel } from "../features/settings/CredentialsPanel";
import { ResetInstance } from "../features/settings/ResetInstance";
import type { LiveModel } from "../state/model";
import type { Page } from "./router";
import { accountModel, DEFAULT_WABA } from "../state/accounts";
import { AccountsPage } from "../features/accounts/AccountsPage";
import { OverviewPage } from "../features/overview/OverviewPage";
import { PhonePanel } from "../features/phones/PhonePanel";
import { FlowPanel } from "../features/flows/FlowPanel";
import { TemplatePanel } from "../features/templates/TemplatePanel";
import { MediaPanel } from "../features/media/MediaPanel";
import { CallbackSettings } from "../features/webhooks/CallbackSettings";
import { WebhookJournal } from "../features/webhooks/WebhookJournal";
import { QuickSend } from "../features/messaging/QuickSend";
import { StructuredPanel } from "../features/messaging/StructuredMessages";
import { ReactionPanel } from "../features/messaging/ConversationActions";
import { MessageLog } from "../features/messaging/MessageLog";
import { FaultPanel } from "../features/diagnostics/FaultPanel";
import { RequestTable } from "../features/diagnostics/RequestLog";
import { SettingsPanel } from "../features/settings/SettingsPanel";
import { EmptyState, PageTitle } from "../components/ui/Primitives";
import { Link } from "./router";
export function Portal({
  model,
  connected,
  page = "overview",
  wabaId = DEFAULT_WABA,
}: {
  model: LiveModel;
  connected: boolean;
  page?: Page;
  wabaId?: string;
}) {
  if (page === "accounts")
    return <AccountsPage state={model.snapshot} connected={connected} />;
  if (page === "settings")
    return (
      <>
        <PageTitle
          title="Instance settings"
          description="These runtime preferences apply to all WABAs."
        />
        <SettingsPanel state={model.snapshot} connected={connected} />
        <DefaultCredential />
        <CredentialsPanel state={model.snapshot} connected={connected} />
        <details className="panel disclosure disclosure--card">
          <summary>Instance diagnostics</summary>
          <FaultPanel
            state={model.snapshot}
            connected={connected}
            wabaId={null}
          />
          <RequestTable model={model} />
        </details>
        <ResetInstance connected={connected} />
      </>
    );
  const scoped = accountModel(model, wabaId);
  const state = scoped.snapshot;
  if (!model.snapshot)
    return (
      <EmptyState title="Connecting to Palomar">
        Waiting for a live snapshot.
      </EmptyState>
    );
  if (!state)
    return (
      <EmptyState title="Account unavailable">
        This WABA does not exist or was deleted.{" "}
        <Link href="/portal/accounts">Choose an account</Link>.
      </EmptyState>
    );
  const scope = { state, connected };
  if (page === "overview") return <OverviewPage model={scoped} />;
  return (
    <div key={`${wabaId}:${page}`}>
      <PageTitle
        title={
          {
            phones: "Phone numbers",
            templates: "Templates",
            flows: "Flows",
            media: "Media library",
            webhooks: "Webhooks",
            messages: "Messages",
            "api-log": "API activity",
            faults: "Fault injection",
          }[page] ?? page
        }
        description={`${state.data.wabas[wabaId]!.name} · ${wabaId}`}
      />
      {page === "phones" && <PhonePanel {...scope} />}
      {page === "templates" && <TemplatePanel {...scope} />}
      {page === "flows" && <FlowPanel {...scope} />}
      {page === "media" && <MediaPanel {...scope} />}
      {page === "webhooks" && (
        <>
          <p className="notice">
            App callback and subscribed fields are shared by this instance. WABA
            activation and callback overrides apply to this account.
          </p>
          <CallbackSettings {...scope} />
          <WebhookFields key={wabaId} {...scope} />
          <WebhookJournal {...scope} />
        </>
      )}
      {page === "messages" && (
        <>
          <QuickSend {...scope} />
          <StructuredPanel {...scope} />
          <ReactionPanel {...scope} />
          <MessageLog state={state} />
        </>
      )}
      {page === "faults" && <FaultPanel {...scope} />}
      {page === "api-log" && (
        <>
          <p className="muted">
            Requests attributed to this WABA by the server. Instance-wide
            requests are not assigned to an account.
          </p>
          <RequestTable model={scoped} />
        </>
      )}
    </div>
  );
}
