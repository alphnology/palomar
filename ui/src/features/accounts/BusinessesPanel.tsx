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
  const listed = businesses.filter((business) =>
    `${business.name} ${business.id}`.toLowerCase().includes(query),
  );
  const wabaCounts = useMemo(() => {
    const counts = new Map<string, number>();
    for (const waba of Object.values(state?.data.wabas ?? {}))
      counts.set(waba.business_id, (counts.get(waba.business_id) ?? 0) + 1);
    return counts;
  }, [state?.data.wabas]);
  return (
    <Card
      title="Businesses"
      detail="Business owners group WABAs. The app and runtime settings remain instance-wide."
    >
      <form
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
        <Button disabled={busy || !state}>Create business</Button>
      </form>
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
      {listed.slice(0, limit).map((business) => (
        <div key={business.id} className="account-business">
          <strong>{business.name}</strong>
          <code>{business.id}</code>
          <span className="muted">
            {(() => {
              const count = wabaCounts.get(business.id) ?? 0;
              return `${count} ${count === 1 ? "WABA" : "WABAs"}`;
            })()}
          </span>
          <ManageBusiness
            key={`${business.id}:${business.name}`}
            business={business}
            busy={busy}
            action={action}
          />
        </div>
      ))}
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
    <details className="disclosure">
      <summary>Manage {business.name}</summary>
      <form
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
      </form>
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
