import { Button, DeleteButton } from "../../components/ui/Primitives";
import { BusinessesPanel } from "./BusinessesPanel";
import { useState } from "react";
import type { Snapshot } from "../../lib/protocol";
import { controlRequest } from "../../lib/api/client";
import { Card, PageTitle } from "../../components/ui/Primitives";
import { Link, portalHref } from "../../app/router";
export function AccountsPage({
  state,
  connected,
}: {
  state: Snapshot | null;
  connected: boolean;
}) {
  const [name, setName] = useState("");
  const [businessId, setBusinessId] = useState("1000000000000000");
  const owner = state?.data.businesses[businessId] ? businessId : "";
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  async function action(work: () => Promise<unknown>, message: string) {
    setBusy(true);
    setError(null);
    setNotice(null);
    try {
      await work();
      setNotice(message);
    } catch (error) {
      setError(
        error instanceof Error ? error.message : "Account update failed.",
      );
    } finally {
      setBusy(false);
    }
  }
  return (
    <>
      <PageTitle
        title="Accounts"
        description="Business accounts and their WABAs in this local instance."
      />
      {error && (
        <p className="notice error" role="alert">
          {error}
        </p>
      )}
      {notice && (
        <p className="notice" role="status">
          {notice}
        </p>
      )}
      <div className="accounts-layout">
        <BusinessesPanel
          state={state}
          busy={busy || !connected}
          action={action}
        />
        <Card
          title="WhatsApp Business Accounts"
          detail="Accounts share an emulator app; phones, templates, subscriptions, and activity have explicit owners."
        >
          <form
            className="inline-form"
            onSubmit={(event) => {
              event.preventDefault();
              void action(async () => {
                await controlRequest("/_emulator/wabas", "POST", {
                  name,
                  business_id: owner,
                });
                setName("");
              }, "WABA created.");
            }}
          >
            <label>
              Owning business
              <select
                value={owner}
                onChange={(event) => setBusinessId(event.target.value)}
                disabled={busy || !connected}
                required
              >
                <option value="" disabled>
                  Choose a business
                </option>
                {Object.values(state?.data.businesses ?? {}).map((business) => (
                  <option key={business.id} value={business.id}>
                    {business.name} · {business.id.slice(-4)}
                  </option>
                ))}
              </select>
            </label>
            {!owner && state && (
              <p className="notice" role="status">
                The selected business is unavailable. Choose an owner before
                creating a WABA.
              </p>
            )}
            <label>
              New WABA name
              <input
                required
                maxLength={100}
                value={name}
                onChange={(event) => setName(event.target.value)}
                disabled={busy || !connected}
              />
            </label>
            <Button
              variant="primary"
              disabled={busy || !connected || !state || !owner}
            >
              Create WABA
            </Button>
          </form>
          <div className="account-cards">
            {Object.values(state?.data.wabas ?? {}).map((waba) => (
              <Account
                key={waba.id}
                id={waba.id}
                name={waba.name}
                business={
                  state?.data.businesses[waba.business_id]?.name ??
                  waba.business_id
                }
                phones={
                  Object.values(state?.data.phone_numbers ?? {}).filter(
                    (phone) => phone.waba_id === waba.id,
                  ).length
                }
                busy={busy || !connected}
                action={action}
              />
            ))}
          </div>
        </Card>
      </div>
    </>
  );
}
function Account({
  id,
  name,
  phones,
  business,
  busy,
  action,
}: {
  id: string;
  name: string;
  phones: number;
  business: string;
  busy: boolean;
  action: (work: () => Promise<unknown>, message: string) => Promise<void>;
}) {
  const [draft, setDraft] = useState(name);
  return (
    <article className="account-card">
      <div>
        <Link href={portalHref(id, "overview")}>
          <strong>{name}</strong>
        </Link>
        <code>{id}</code>
        <span className="muted">{business}</span>
        <span className="tag">
          {phones} {phones === 1 ? "phone number" : "phone numbers"}
        </span>
      </div>
      <details className="disclosure">
        <summary>Manage account</summary>
        <form
          onSubmit={(event) => {
            event.preventDefault();
            void action(
              () =>
                controlRequest(`/_emulator/wabas/${id}`, "PATCH", {
                  name: draft,
                }),
              "WABA renamed.",
            );
          }}
        >
          <label>
            Account name
            <input
              value={draft}
              maxLength={100}
              required
              onChange={(event) => setDraft(event.target.value)}
              disabled={busy}
            />
          </label>
          <Button disabled={busy || draft.trim() === name}>
            Rename account
          </Button>
        </form>
        <p className="muted">
          Deletion is allowed only for an empty account. The default account is
          retained for compatibility.
        </p>
        <DeleteButton
          name="account"
          disabled={busy || id === "1000000000000101"}
          description={`Delete ${name} (${id})? Only an empty WABA can be removed. Its issued credentials will be revoked.`}
          remove={() =>
            action(
              () => controlRequest(`/_emulator/wabas/${id}`, "DELETE"),
              "Empty WABA deleted.",
            )
          }
        />
      </details>
    </article>
  );
}
