// One explicit route table keeps account context stable across navigation and refresh.
import type { AnchorHTMLAttributes } from "react";
import {
  Link as RouterLink,
  useInRouterContext,
  useLocation,
} from "react-router";
export { useNavigate as useNavigation } from "react-router";
import { DEFAULT_WABA } from "../state/accounts";
export const pages = [
  "overview",
  "phones",
  "templates",
  "flows",
  "media",
  "webhooks",
  "messages",
  "api-log",
  "faults",
  "settings",
  "accounts",
] as const;
export type Page = (typeof pages)[number];
export interface Route {
  surface: "portal" | "simulator";
  page: Page;
  waba: string;
  invalid: boolean;
}
export function routeFor(input: string): Route {
  const [path = "/portal", query = ""] = input.split("?", 2);
  const selected = new URLSearchParams(query).get("waba") ?? DEFAULT_WABA;
  const base: Route = {
    surface: "portal",
    page: "overview",
    waba: selected,
    invalid: !/^\d{1,32}$/.test(selected),
  };
  if (path === "/simulator" || path === "/simulator/")
    return { ...base, surface: "simulator" };
  if (path === "/portal" || path === "/portal/" || path === "/") return base;
  const parts = path.split("/").filter(Boolean);
  if (parts[0] !== "portal") return { ...base, invalid: true };
  if (
    parts.length === 2 &&
    (parts[1] === "accounts" || parts[1] === "settings")
  )
    return { ...base, page: parts[1] };
  // An account URL without a page opens that account's overview.
  if (parts.length === 3 && parts[1] === "wabas") parts.push("overview");
  if (
    parts.length !== 4 ||
    parts[1] !== "wabas" ||
    !pages.includes(parts[3] as Page)
  )
    return { ...base, invalid: true };
  let waba: string;
  try {
    waba = decodeURIComponent(parts[2]!);
  } catch {
    return { ...base, invalid: true };
  }
  return {
    ...base,
    waba,
    page: parts[3] as Page,
    invalid: !/^\d{1,32}$/.test(waba),
  };
}
export function portalHref(waba: string, page: Page): string {
  return page === "accounts" || page === "settings"
    ? `/portal/${page}${waba === DEFAULT_WABA ? "" : `?waba=${encodeURIComponent(waba)}`}`
    : `/portal/wabas/${encodeURIComponent(waba)}/${page}`;
}
export function useRoute() {
  const location = useLocation();
  return routeFor(location.pathname + location.search);
}
export function Link({
  href,
  ...props
}: AnchorHTMLAttributes<HTMLAnchorElement> & { href: string }) {
  const routed = useInRouterContext();
  return routed ? (
    <RouterLink {...props} to={href} />
  ) : (
    <a {...props} href={href} />
  );
}
