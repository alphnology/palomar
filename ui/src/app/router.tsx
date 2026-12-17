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
export type ChatView = "web" | "mobile";
export interface Route {
  surface: "portal" | "simulator" | "user" | "flow-preview";
  page: Page;
  waba: string;
  invalid: boolean;
  /** The simulated user a single-user chat link opens. */
  user?: string;
  /** A view the link pins; otherwise the chat follows the screen width. */
  view?: ChatView;
  /** The business number whose chat is open. */
  phone?: string;
  /** A local QR preview whose message prefills its business number's chat. */
  qr?: string;
  /** The Flow and token a Graph `preview` link opens. */
  flow?: string;
  token?: string;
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
  const user = /^\/simulator\/users\/([^/]+)\/?$/.exec(path);
  if (user) {
    const params = new URLSearchParams(query);
    // An omitted account lets the chat pick the user's most recent one.
    const waba = params.get("waba") ?? "";
    const view = params.get("view");
    const phone = params.get("phone");
    const qr = params.get("qr");
    let id = "";
    try {
      id = decodeURIComponent(user[1]!);
    } catch {
      return { ...base, invalid: true };
    }
    return {
      surface: "user",
      page: "overview",
      waba,
      user: id,
      ...(view === "web" || view === "mobile" ? { view } : {}),
      ...(phone && /^\d{1,32}$/.test(phone) ? { phone } : {}),
      ...(qr ? { qr } : {}),
      invalid:
        !/^\d{5,20}$/.test(id) || (waba !== "" && !/^\d{1,32}$/.test(waba)),
    };
  }
  // The link a Flow's Graph `preview` field returns.
  const preview = /^\/portal\/flows\/(\d{1,32})\/preview\/?$/.exec(path);
  if (preview) {
    const token = new URLSearchParams(query).get("token") ?? "";
    return {
      ...base,
      surface: "flow-preview",
      flow: preview[1]!,
      token,
      invalid: !/^[0-9a-f]{32}$/.test(token),
    };
  }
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
/** A link that opens one simulated user's WhatsApp, optionally pinned to an account, chat, or view. */
export function userChatHref(
  waId: string,
  {
    waba,
    view,
    phone,
    qr,
  }: { waba?: string; view?: ChatView; phone?: string; qr?: string } = {},
): string {
  const params = new URLSearchParams();
  if (waba) params.set("waba", waba);
  if (phone) params.set("phone", phone);
  if (view) params.set("view", view);
  if (qr) params.set("qr", qr);
  const query = params.toString();
  return `/simulator/users/${encodeURIComponent(waId)}${query ? `?${query}` : ""}`;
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
