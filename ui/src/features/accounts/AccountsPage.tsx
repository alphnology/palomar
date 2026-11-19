import { LongSelect } from "../../components/ui/LongSelect";
import {
  Button,
  DeleteButton,
  PAGE_SIZE,
  ShowMore,
} from "../../components/ui/Primitives";
import { BusinessesPanel } from "./BusinessesPanel";
import { useMemo, useState } from "react";
import type { Snapshot } from "../../lib/protocol";
import { controlRequest } from "../../lib/api/client";
import { Card, PageTitle } from "../../components/ui/Primitives";
import { Link, portalHref } from "../../app/router";
import { byName } from "./sort";
import { Form } from "../../components/ui/Form";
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
  const [limit, setLimit] = useState(PAGE_SIZE);
  const query = search.trim().toLowerCase();
  // Count once per change of numbers, not once per row on every render.
  const phoneCounts = useMemo(() => {
    const counts = new Map<string, number>();
    for (const phone of Object.values(state?.data.phone_numbers ?? {}))
      counts.set(phone.waba_id, (counts.get(phone.waba_id) ?? 0) + 1);
    return counts;
  }, [state?.data.phone_numbers]);
  const wabas = Object.values(state?.data.wabas ?? {});
  const listed = wabas
    .filter((waba) =>
      `${waba.name} ${waba.id} ${state?.data.businesses[waba.business_id]?.name ?? ""}`
        .toLowerCase()
        .includes(query),
    )
    .sort((a, b) => byName(a.name, b.name));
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
      <div className="accounts-stack">
        <Card
          title="WhatsApp Business Accounts"
          detail="Each WABA has its own phone numbers, templates, webhooks, and activity. Open one to work in it."
        >
          <details className="disclosure">
            <summary>Add a WABA</summary>
            <Form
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
                <LongSelect
                  value={owner}
                  onChange={setBusinessId}
                  disabled={busy || !connected}
                  required
                  placeholder="Choose a business"
                  options={Object.values(state?.data.businesses ?? {}).map(
                    (business) => ({
                      value: business.id,
                      label: `${business.name} · ${business.id.slice(-4)}`,
                    }),
                  )}
                />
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
            </Form>
          </details>
          <label className="account-search">
            Filter WABAs
            <input
              type="search"
              placeholder="Name, ID, or business"
              value={search}
              onChange={(event) => {
                setSearch(event.target.value);
                setLimit(PAGE_SIZE);
              }}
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
                {listed.slice(0, limit).map((waba) => (
                  <Account
                    key={waba.id}
                    id={waba.id}
                    name={waba.name}
                    business={
                      state?.data.businesses[waba.business_id]?.name ??
                      waba.business_id
                    }
                    phones={phoneCounts.get(waba.id) ?? 0}
                    busy={busy || !connected}
                    action={action}
                  />
                ))}
              </tbody>
            </table>
          </div>
          <ShowMore
            shown={Math.min(limit, listed.length)}
            total={listed.length}
            noun="WABAs"
            onMore={() => setLimit(limit + PAGE_SIZE)}
          />
          {wabas.length > 0 && listed.length === 0 && (
            <p className="empty">No WABAs match “{search.trim()}”.</p>
          )}
          <p className="table-footer muted">
            {listed.length === wabas.length
              ? `${wabas.length} ${wabas.length === 1 ? "WABA" : "WABAs"}`
              : `${listed.length} of ${wabas.length} WABAs`}
          </p>
        </Card>
        <BusinessesPanel
          state={state}
          busy={busy || !connected}
          action={action}
        />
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
          <Form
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
          </Form>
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
