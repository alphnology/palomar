import { useRef, useState } from "react";
import type { Snapshot } from "../lib/protocol";
import { Link, portalHref } from "./router";
import type { Page } from "./router";

/** Long WABA lists get a search next to the switcher; short ones keep the select alone. */
export const FINDER_THRESHOLD = 8;

export function WabaFinder({
  data,
  page,
}: {
  data: Snapshot["data"];
  page: Page;
}) {
  const [query, setQuery] = useState("");
  const details = useRef<HTMLDetailsElement>(null);
  const wabas = Object.values(data.wabas);
  if (wabas.length <= FINDER_THRESHOLD) return null;
  const text = query.trim().toLowerCase();
  const matches = wabas
    .filter((waba) =>
      `${waba.name} ${waba.id} ${data.businesses[waba.business_id]?.name ?? ""}`
        .toLowerCase()
        .includes(text),
    )
    .slice(0, 50);
  function close() {
    if (details.current) details.current.open = false;
    setQuery("");
  }
  return (
    <details
      className="waba-finder"
      ref={details}
      // The panel mounts closed, so focus the search when it opens.
      onToggle={(event) => {
        if (event.currentTarget.open)
          event.currentTarget.querySelector("input")?.focus();
      }}
      onKeyDown={(event) => {
        if (event.key === "Escape") {
          close();
          details.current?.querySelector("summary")?.focus();
        }
      }}
    >
      <summary aria-label="Find a WABA">Find</summary>
      <div className="waba-finder-panel">
        <label className="sr-only" htmlFor="waba-finder-search">
          Search WABAs
        </label>
        <input
          id="waba-finder-search"
          type="search"
          placeholder="Name, ID, or business"
          value={query}
          onChange={(event) => setQuery(event.target.value)}
        />
        <ul aria-label="Matching WABAs">
          {matches.map((waba) => (
            <li key={waba.id}>
              <Link href={portalHref(waba.id, page)} onClick={close}>
                <strong>{waba.name}</strong>
                <small>
                  {data.businesses[waba.business_id]?.name} · {waba.id}
                </small>
              </Link>
            </li>
          ))}
        </ul>
        {matches.length === 0 && <p className="muted">No WABAs match.</p>}
      </div>
    </details>
  );
}
