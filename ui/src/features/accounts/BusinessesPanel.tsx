import {
  Button,
  DeleteButton,
  PAGE_SIZE,
  ShowMore,
} from "../../components/ui/Primitives";
import { useMemo, useState } from "react";
import type { Business, Snapshot } from "../../lib/protocol";
import { Card } from "../../components/ui/Primitives";
import { controlRequest } from "../../lib/api/client";
import { byName } from "./sort";
import { Form } from "../../components/ui/Form";
/** A filter helps once the list no longer fits at a glance. */
const FILTER_THRESHOLD = 10;
type Action = (work: () => Promise<unknown>, message: string) => Promise<void>;
export function BusinessesPanel({
  state,
  busy,
  action,
}: {
  state: Snapshot | null;
  busy: boolean;
  action: Action;
}) {
  const [name, setName] = useState("");
  const [search, setSearch] = useState("");
  const [limit, setLimit] = useState(PAGE_SIZE);
  const businesses = Object.values(state?.data.businesses ?? {});
  const searchable = businesses.length > FILTER_THRESHOLD;
  // A hidden filter must not keep narrowing the list.
  const query = searchable ? search.trim().toLowerCase() : "";
  const listed = businesses
    .filter((business) =>
      `${business.name} ${business.id}`.toLowerCase().includes(query),
    )
    .sort((a, b) => byName(a.name, b.name));
  const wabaCounts = useMemo(() => {
    const counts = new Map<string, number>();
    for (const waba of Object.values(state?.data.wabas ?? {}))
      counts.set(waba.business_id, (counts.get(waba.business_id) ?? 0) + 1);
    return counts;
  }, [state?.data.wabas]);
  return (
    <Card
      title="Businesses"
      detail="Businesses own WABAs. The app and runtime settings are shared by all of them."
    >
      <details className="disclosure">
        <summary>Add a business</summary>
        <Form
          className="inline-form"
          onSubmit={(event) => {
            event.preventDefault();
            void action(async () => {
              await controlRequest("/_palomar/businesses", "POST", { name });
              setName("");
            }, "Business created.");
          }}
        >
          <label>
            New business name
            <input
              value={name}
              maxLength={100}
              required
              disabled={busy}
              onChange={(event) => setName(event.target.value)}
            />
          </label>
          <Button variant="primary" disabled={busy || !state}>
            Create business
          </Button>
        </Form>
      </details>
      {searchable && (
        <label className="account-search">
          Filter businesses
          <input
            type="search"
            placeholder="Name or ID"
            value={search}
            onChange={(event) => {
              setSearch(event.target.value);
              setLimit(PAGE_SIZE);
            }}
          />
        </label>
      )}
      <div className="table-scroll">
        <table className="account-table">
          <caption className="sr-only">Businesses</caption>
          <thead>
            <tr>
              <th>Business</th>
              <th>WABAs</th>
              <th>Manage</th>
            </tr>
          </thead>
          <tbody>
            {listed.slice(0, limit).map((business) => (
              <tr key={business.id}>
                <td>
                  <strong>{business.name}</strong>
                  <small>
                    <code>{business.id}</code>
                  </small>
                </td>
                <td>{wabaCounts.get(business.id) ?? 0}</td>
                <td>
                  <ManageBusiness
                    key={`${business.id}:${business.name}`}
                    business={business}
                    busy={busy}
                    action={action}
                  />
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      {query && listed.length === 0 && (
        <p className="empty">No businesses match “{search.trim()}”.</p>
      )}
      <ShowMore
        shown={Math.min(limit, listed.length)}
        total={listed.length}
        noun="businesses"
        onMore={() => setLimit(limit + PAGE_SIZE)}
      />
    </Card>
  );
}
function ManageBusiness({
  business,
  busy,
  action,
}: {
  business: Business;
  busy: boolean;
  action: Action;
}) {
  const [name, setName] = useState(business.name);
  return (
    <details className="row-manage">
      <summary aria-label={`Manage ${business.name}`}>Manage</summary>
      <Form
        onSubmit={(event) => {
          event.preventDefault();
          void action(
            () =>
              controlRequest(`/_palomar/businesses/${business.id}`, "PATCH", {
                name,
              }),
            "Business renamed.",
          );
        }}
      >
        <label>
          Business name
          <input
            value={name}
            onChange={(event) => setName(event.target.value)}
            required
            maxLength={100}
            disabled={busy}
          />
        </label>
        <Button disabled={busy || name.trim() === business.name}>
          Rename business
        </Button>
      </Form>
      <p className="muted">
        Only an empty business without WABAs or catalogs can be deleted.
        Existing WABA ownership cannot be moved.
      </p>
      <DeleteButton
        name="business"
        disabled={busy || business.id === "1000000000000000"}
        description={`Delete ${business.name} (${business.id})? Only a business without WABAs or catalogs can be removed.`}
        remove={() =>
          action(
            () =>
              controlRequest(`/_palomar/businesses/${business.id}`, "DELETE"),
            "Empty business deleted.",
          )
        }
      />
    </details>
  );
}
