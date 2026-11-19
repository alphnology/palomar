// Light, dark or follow the system: three icon buttons, one pressed.
import type { ThemeChoice } from "../../state/theme";
import { setThemeChoice, useThemeChoice } from "../../state/theme";

const OPTIONS: { value: ThemeChoice; label: string; icon: string }[] = [
  {
    value: "light",
    label: "Light",
    icon: "M12 4V2 M12 22v-2 M4 12H2 M22 12h-2 M5.6 5.6 4.2 4.2 M19.8 19.8l-1.4-1.4 M5.6 18.4l-1.4 1.4 M19.8 4.2l-1.4 1.4 M16 12a4 4 0 1 1-8 0 4 4 0 0 1 8 0Z",
  },
  {
    value: "dark",
    label: "Dark",
    icon: "M20 14.5A8 8 0 0 1 9.5 4 8 8 0 1 0 20 14.5Z",
  },
  {
    value: "system",
    label: "System",
    icon: "M3 5h18v11H3Z M8 20h8 M12 16v4",
  },
];

export function ThemeSwitch({ className = "" }: { className?: string }) {
  const choice = useThemeChoice();
  return (
    <div
      className={`theme-switch ${className}`}
      role="group"
      aria-label="Theme"
    >
      {OPTIONS.map(({ value, label, icon }) => (
        <button
          key={value}
          type="button"
          aria-pressed={choice === value}
          title={value === "system" ? "Match the system" : `${label} theme`}
          onClick={() => setThemeChoice(value)}
        >
          <svg
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            strokeWidth="1.8"
            strokeLinecap="round"
            strokeLinejoin="round"
            aria-hidden="true"
          >
            <path d={icon} />
          </svg>
          <span className="sr-only">{label}</span>
        </button>
      ))}
    </div>
  );
}
