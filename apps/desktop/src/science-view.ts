// What the Science screen says, computed from the core's answer. Volunteer work is never worded as mining or as paid.
import type { ScienceState, ScienceView } from "./commands.ts";

export const SCIENCE_NOTICE = "Voluntary and unpaid: no coins and no reward. It is not mining and does not change your blocks.";

export function stateLabel(state: ScienceState): string {
  return { off: "Off", connecting: "Connecting", computing: "Computing", waiting: "Waiting", paused: "Paused", unreachable: "Server unreachable", stopped: "Stopped" }[state];
}

export function stateTone(state: ScienceState): "live" | "info" | "warning" | "neutral" {
  if (state === "computing") return "live";
  if (state === "connecting" || state === "waiting") return "info";
  if (state === "unreachable" || state === "stopped") return "warning";
  return "neutral";
}

/** What the server measured for this computer, summed over its devices; `null` until the server has answered once. */
export function measured(history: ScienceView["history"]): { units: number; accepted: number; refused: number; champions: number; gainPpm: number } | null {
  const all = Object.values(history.measured);
  if (all.length === 0) return null;
  const sum = { units: 0, accepted: 0, refused: 0, champions: 0, gainPpm: 0 };
  for (const m of all) {
    sum.units += m.units;
    sum.accepted += m.accepted;
    sum.refused += m.refused;
    sum.champions += m.champions;
    for (const t of Object.values(m.tasks)) sum.gainPpm += t.gain_ppm;
  }
  return sum;
}

/** Millionths of the task's baseline error, as a percentage with four decimals. */
export function gainText(ppm: number): string {
  return `${(ppm / 10_000).toFixed(4)} %`;
}

export function megabytes(bytes: number): string {
  return `${(bytes / 1_000_000).toFixed(1)} MB`;
}

/** Data moved today (UTC): the core's count belongs to the day it names. */
export function trafficToday(history: ScienceView["history"], nowMs: number): number {
  return history.day === Math.floor(nowMs / 86_400_000) ? history.day_bytes : 0;
}
