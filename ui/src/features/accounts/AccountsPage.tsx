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
  const [search, setSearch] = useState("");
  const query = search.trim().toLowerCase();
  const wabas = Object.values(state?.data.wabas ?? {});
  const listed = wabas.filter((waba) =>
    `${waba.name} ${waba.id} ${state?.data.businesses[waba.business_id]?.name ?? ""}`
      .toLowerCase()
      .includes(query),
  );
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
        <p className="notice success" role="status">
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
                await controlRequest("/_palomar/wabas", "POST", {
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
          <label className="account-search">
            Filter WABAs
            <input
              type="search"
              placeholder="Name, ID, or business"
              value={search}
              onChange={(event) => setSearch(event.target.value)}
            />
          </label>
          <div className="table-scroll">
            <table className="account-table">
              <caption className="sr-only">WhatsApp Business Accounts</caption>
              <thead>
                <tr>
                  <th>WABA</th>
                  <th>Business</th>
                  <th>Phone numbers</th>
                  <th>Manage</th>
                </tr>
              </thead>
              <tbody>
                {listed.map((waba) => (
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
              </tbody>
            </table>
          </div>
          {wabas.length > 0 && listed.length === 0 && (
            <p className="empty">No WABAs match “{search.trim()}”.</p>
          )}
          <p className="table-footer muted">
            {listed.length === wabas.length
              ? `${wabas.length} ${wabas.length === 1 ? "WABA" : "WABAs"}`
              : `${listed.length} of ${wabas.length} WABAs`}
          </p>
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
    <tr>
      <td>
        <Link href={portalHref(id, "overview")}>
          <strong>{name}</strong>
        </Link>
        <small>
          <code>{id}</code>
        </small>
      </td>
      <td className="muted">{business}</td>
      <td>{phones}</td>
      <td>
        <details className="row-manage">
          <summary aria-label={`Manage ${name}`}>Manage</summary>
          <form
            onSubmit={(event) => {
              event.preventDefault();
              void action(
                () =>
                  controlRequest(`/_palomar/wabas/${id}`, "PATCH", {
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
            Deletion is allowed only for an empty account. The default account
            is retained for compatibility.
          </p>
          <DeleteButton
            name="account"
            disabled={busy || id === "1000000000000101"}
            description={`Delete ${name} (${id})? Only an empty WABA can be removed. Its issued credentials will be revoked.`}
            remove={() =>
              action(
                () => controlRequest(`/_palomar/wabas/${id}`, "DELETE"),
                "Empty WABA deleted.",
              )
            }
          />
        </details>
      </td>
    </tr>
  );
}
