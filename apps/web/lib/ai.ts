// The AI trained by the miners, as the site shows it (ADR 0142, 0146, 0149). Pure functions: the API gives decimals as strings and the
// site reads them only to display them. An unknown value is written as unknown, never as 0, and a model that has not been scored shows no score.
import type { Ai, AiModel, AiWindow } from "@swanomaly/sdk";

/** A decimal of the API as a number, or null when the API has none. */
export function decimal(s: string | null | undefined): number | null {
  if (s === null || s === undefined) return null;
  const v = Number(s);
  return Number.isFinite(v) ? v : null;
}

/** A window that counted at least one scored run. */
export function isScored(w: AiWindow | null | undefined): w is AiWindow {
  return !!w && w.scored_runs > 0 && decimal(w.skill) !== null;
}

/** The skill of a window as a signed percentage: 1 minus the model's error over the constant guess's error, times 100. Null when not scored. */
export function skillPercent(w: AiWindow | null | undefined): number | null {
  return isScored(w) ? (decimal(w.skill) as number) * 100 : null;
}

/** "+12.4 %", "-3.0 %", or null when the window is not scored. */
export function skillLabel(w: AiWindow | null | undefined): string | null {
  const p = skillPercent(w);
  if (p === null) return null;
  return `${p > 0 ? "+" : ""}${p.toFixed(1)} %`;
}

export type Verdict = "better" | "level" | "worse" | "none";

/** Is the model better than the constant guess on that window? "level" is a skill of exactly zero. */
export function verdict(w: AiWindow | null | undefined): Verdict {
  const p = skillPercent(w);
  if (p === null) return "none";
  return p > 0 ? "better" : p < 0 ? "worse" : "level";
}

/** The error of a model or of its baseline, to four decimals, or null. */
export function errorLabel(s: string | null | undefined): string | null {
  const v = decimal(s);
  return v === null ? null : v.toFixed(4);
}

export type ProgressState = "unknown" | "waiting" | "scored";

export interface AiProgress {
  state: ProgressState;
  /** Chain height read with the models, or null when the API did not answer. */
  height: number | null;
  windowBlocks: number;
  /** First height at which a block scores anything. */
  firstScored: number | null;
  /** The height of the block that closes the first scored window. */
  firstClose: number | null;
  /** Blocks left until that window closes, 0 once it has. */
  blocksToFirstClose: number | null;
  /** Models that have a closed window with scored runs. */
  modelsScored: number;
  /** Models the chain trains. */
  models: number;
}

/** The block that closes the window holding `height`: the last height of its 720. */
export function windowClose(height: number, windowBlocks: number): number {
  return (Math.floor(height / windowBlocks) + 1) * windowBlocks - 1;
}

/** Where the chain stands on the way to its first scored window, from what the API says. Null input: everything unknown. */
export function aiProgress(ai: Ai | null, fallbackWindow = 720): AiProgress {
  if (!ai) {
    return { state: "unknown", height: null, windowBlocks: fallbackWindow, firstScored: null, firstClose: null, blocksToFirstClose: null, modelsScored: 0, models: 0 };
  }
  const firstClose = windowClose(ai.first_scored_height, ai.window_blocks);
  const modelsScored = ai.models.filter((m) => isScored(m.last_frozen)).length;
  return {
    state: modelsScored > 0 ? "scored" : "waiting",
    height: ai.height,
    windowBlocks: ai.window_blocks,
    firstScored: ai.first_scored_height,
    firstClose,
    blocksToFirstClose: Math.max(0, firstClose - ai.height),
    modelsScored,
    models: ai.models.length,
  };
}

export type ModelPhase = "unknown" | "waiting" | "open" | "closed";

export interface ModelView {
  code: string;
  tableId: number;
  phase: ModelPhase;
  /** Training steps taken since the genesis (the model's version). Null when unknown. */
  steps: number | null;
  /** The last closed window with scored runs, if any. */
  closed: AiWindow | null;
  /** The window being filled, if it has scored runs. */
  open: AiWindow | null;
}

/** One model as the board shows it. A model the API does not list is "unknown", never "no score". */
export function modelView(code: string, tableId: number, ai: Ai | null): ModelView {
  if (!ai) return { code, tableId, phase: "unknown", steps: null, closed: null, open: null };
  const m: AiModel | undefined = ai.models.find((x) => x.table_id === tableId);
  if (!m) return { code, tableId, phase: "unknown", steps: null, closed: null, open: null };
  const closed = isScored(m.last_frozen) ? m.last_frozen : null;
  const open = isScored(m.open_window) ? m.open_window : null;
  return { code, tableId, phase: closed ? "closed" : open ? "open" : "waiting", steps: m.version, closed, open };
}

/** The sentence under a model: what is known, in plain words, and nothing more. */
export function modelSentence(v: ModelView): string {
  switch (v.phase) {
    case "unknown":
      return "Not reachable from here right now.";
    case "waiting":
      return "Training. Waiting for the first scored window.";
    case "open":
      return `A window is open with ${v.open!.scored_runs.toLocaleString("en-US")} scored records so far. It closes at the end of its 720 blocks.`;
    case "closed": {
      const w = v.closed!;
      const label = skillLabel(w)!;
      const verdictText = verdict(w) === "better" ? "better than the constant guess" : verdict(w) === "level" ? "level with the constant guess" : "not better than the constant guess";
      return `Last closed window: ${label}, ${verdictText}, on ${w.scored_runs.toLocaleString("en-US")} held-out records.`;
    }
  }
}

export interface ScoringClock {
  /** Windows closed since scoring began. */
  closed: number;
  /** The height of the block that closes the next window. */
  nextClose: number;
  /** Blocks left until then; 0 when the block at this height is the one that closes it. */
  blocksToNext: number;
}

/** The clock of the windows at a given height: scoring starts at `firstScored`, and a window closes on the last block of each run of `windowBlocks`. */
export function scoringClock(height: number, firstScored: number, windowBlocks: number): ScoringClock {
  const firstClose = windowClose(firstScored, windowBlocks);
  if (height < firstClose) return { closed: 0, nextClose: firstClose, blocksToNext: firstClose - height };
  const closed = Math.floor((height - firstClose) / windowBlocks) + 1;
  const nextClose = windowClose(height, windowBlocks);
  return { closed, nextClose, blocksToNext: nextClose - height };
}
