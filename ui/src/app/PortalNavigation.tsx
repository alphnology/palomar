import type { MouseEvent } from "react";
import type { Page, Route } from "./router";
import { Link, portalHref } from "./router";
const groups: { label: string; items: { page: Page; label: string }[] }[] = [
  {
    label: "Account",
    items: [
      { page: "overview", label: "Overview" },
      { page: "phones", label: "Phone numbers" },
      { page: "templates", label: "Templates" },
      { page: "flows", label: "Flows" },
      { page: "media", label: "Media" },
      { page: "messages", label: "Send messages" },
      { page: "webhooks", label: "Webhooks" },
    ],
  },
  {
    label: "Diagnostics",
    items: [
      { page: "api-log", label: "API log" },
      { page: "faults", label: "Faults" },
    ],
  },
  {
    label: "Instance",
    items: [
      { page: "accounts", label: "Accounts" },
      { page: "settings", label: "Settings" },
    ],
  },
];
const icons: Record<Page, string> = {
  overview: "M3 3h7v8H3z M14 3h7v5h-7z M14 12h7v9h-7z M3 15h7v6H3z",
  phones:
    "M7 2h10a2 2 0 0 1 2 2v16a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2z M10 18h4",
  templates: "M6 3h12v18H6z M9 7h6 M9 11h6 M9 15h4",
  flows: "M4 4h16v16H4z M8 8h8 M8 12h8 M8 16h4",
  media: "M3 4h18v16H3z M3 16l5-5 4 4 3-3 6 6 M15 8h.01",
  messages: "M3 4h18v13H8l-5 4z M7 8h10 M7 12h7",
  webhooks:
    "M8 6h8 M8 6a2 2 0 1 0-4 0 2 2 0 0 0 4 0 M20 6a2 2 0 1 0-4 0 2 2 0 0 0 4 0 M14 18a2 2 0 1 0-4 0 2 2 0 0 0 4 0 M7 8l4 8 M17 8l-4 8",
  "api-log": "M5 3h14v18H5z M8 7h8 M8 11h8 M8 15h5",
  faults: "M12 3L2 21h20z M12 9v5 M12 17h.01",
  accounts: "M3 21h18 M5 21V8l7-5 7 5v13 M9 21v-6h6v6",
  settings: "M4 7h16 M4 17h16 M8 4v6 M16 14v6",
};
export function PortalNavigation({
  route,
  open,
  onNavigate,
}: {
  route: Route;
  open: boolean;
  onNavigate: () => void;
}) {
  function click(event: MouseEvent<HTMLAnchorElement>) {
    if (
      !event.defaultPrevented &&
      event.button === 0 &&
      !event.metaKey &&
      !event.ctrlKey &&
      !event.shiftKey &&
      !event.altKey
    )
      onNavigate();
  }
  return (
    <aside className={`portal-sidebar${open ? " is-open" : ""}`}>
      <nav
        id="portal-navigation"
        className="portal-navigation"
        aria-label="Portal sections"
      >
        {groups.map((group) => (
          <div className="navigation-group" key={group.label}>
            <p className="navigation-label">{group.label}</p>
            {group.items.map((item) => (
              <Link
                key={item.page}
                href={portalHref(route.waba, item.page)}
                aria-current={
                  !route.invalid && route.page === item.page
                    ? "page"
                    : undefined
                }
                onClick={click}
              >
                <svg
                  viewBox="0 0 24 24"
                  fill="none"
                  stroke="currentColor"
                  strokeWidth="1.7"
                  strokeLinecap="round"
                  strokeLinejoin="round"
                  aria-hidden="true"
                  focusable="false"
                >
                  <path d={icons[item.page]} />
                </svg>
                <span>{item.label}</span>
              </Link>
            ))}
          </div>
        ))}
      </nav>
    </aside>
  );
}
