import type { PhoneSettings } from "../../protocol";

/** A number's registration in plain words, as tables and badges show it. */
export function registrationLabel(settings: PhoneSettings | undefined): string {
  if (!settings) return "Unknown";
  const state =
    settings.registration === "registered" ? "Registered" : "Not registered";
  return settings.two_step_enabled ? `${state} · 2-step PIN` : state;
}
