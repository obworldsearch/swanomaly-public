// The AI page (ADR 0142): how the held-out score is shown. The API gives decimals as strings; they are read here only to be displayed.
import type { AiModel, AiWindow } from "@swanomaly/sdk";

/** A six-digit decimal of the API as a number, or null when the window has no scored run. */
export function decimal(s: string | null | undefined): number | null {
  if (s === null || s === undefined) return null;
  const v = Number(s);
  return Number.isFinite(v) ? v : null;
}

/** The skill (1 minus the model's error over the baseline's) as a signed percentage: "+12.4 %" means the model's error is 12.4 % lower than the baseline's. */
export function skillText(w: AiWindow | null | undefined): string {
  const v = decimal(w?.skill);
  if (v === null) return "Not scored yet";
  const pct = v * 100;
  return `${pct > 0 ? "+" : ""}${pct.toFixed(1)} %`;
}

/** A mean squared error for display (three or four significant digits are enough to compare). */
export function brierText(s: string | null | undefined): string {
  const v = decimal(s);
  return v === null ? "-" : v.toFixed(4);
}

/** True when at least one window of the model has scored runs. */
export function hasScore(m: AiModel): boolean {
  return (m.last_frozen?.scored_runs ?? 0) > 0 || (m.open_window?.scored_runs ?? 0) > 0;
}
