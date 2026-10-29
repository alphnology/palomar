import { Button, DeleteButton } from "../../components/ui/Primitives";
import { useState } from "react";
import type { Business, Snapshot } from "../../lib/protocol";
import { Card } from "../../components/ui/Primitives";
import { Link, portalHref } from "../../app/router";
import { controlRequest } from "../../lib/api/client";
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
            await controlRequest("/_emulator/businesses", "POST", { name });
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
      {Object.values(state?.data.businesses ?? {}).map((business) => (
        <div key={business.id} className="account-business">
          <strong>{business.name}</strong>
          <code>{business.id}</code>
          {Object.values(state?.data.wabas ?? {})
            .filter((waba) => waba.business_id === business.id)
            .map((waba) => (
              <Link key={waba.id} href={portalHref(waba.id, "overview")}>
                {waba.name}
                <small>{waba.id}</small>
              </Link>
            ))}
          <ManageBusiness
            key={`${business.id}:${business.name}`}
            business={business}
            busy={busy}
            action={action}
          />
        </div>
      ))}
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
              controlRequest(`/_emulator/businesses/${business.id}`, "PATCH", {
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
              controlRequest(`/_emulator/businesses/${business.id}`, "DELETE"),
            "Empty business deleted.",
          )
        }
      />
    </details>
  );
}
