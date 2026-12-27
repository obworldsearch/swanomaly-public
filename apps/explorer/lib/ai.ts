// The AI pages (ADR 0142): how the held-out score is read and drawn. The API gives decimals as strings; they are read here only to be
// displayed. Nothing in this file invents a figure: every value is the API's, or a count that follows from the chain's own rules
// (one training step per block won on a table, a window of 720 blocks).
import type { Ai, AiModel, AiWindow } from "@swanomaly/sdk";
import type { AiHistory } from "@swanomaly/sdk/ai-history";

/** A six-digit decimal of the API as a number, or null when the window has no scored run. */
export function decimal(s: string | null | undefined): number | null {
  if (s === null || s === undefined) return null;
  const v = Number(s);
  return Number.isFinite(v) ? v : null;
}

/** The skill of a window as a number, or null when the window has no scored run (never 0 for unknown). */
export function skillNumber(w: AiWindow | null | undefined): number | null {
  if (!w || w.scored_runs <= 0) return null;
  return decimal(w.skill);
}

/** The skill (1 minus the model's error over the baseline's) as a signed percentage: "+12.4 %" means the model's error is 12.4 % lower than the baseline's. */
export function skillText(w: AiWindow | null | undefined): string {
  const v = decimal(w?.skill);
  if (v === null) return "Not scored yet";
  const pct = v * 100;
  return `${pct > 0 ? "+" : ""}${pct.toFixed(1)} %`;
}

/** The same signed percentage for a bare number. */
export function percentText(v: number): string {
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

/** The model's error as a share of its own constant guess's error (1 means level with the guess, below 1 is better), or null when unknown. */
export function errorShare(w: AiWindow | null | undefined): number | null {
  if (!w || w.scored_runs <= 0) return null;
  const model = decimal(w.brier);
  const base = decimal(w.baseline_brier);
  if (model === null || base === null || base <= 0) return null;
  return model / base;
}

/** Where a skill sits on the gauge, 0 (-100 %) to 1 (+100 %), 0.5 at the constant guess. A skill past either end stays on the end. */
export function gaugeAt(skill: number): number {
  return (Math.min(1, Math.max(-1, skill)) + 1) / 2;
}

export type Verdict = "above" | "level" | "below";

/** Above, level with or below the model's own constant guess. "Level" is anything that rounds to 0.0 % at one decimal. */
export function verdictOf(skill: number): Verdict {
  const shown = Math.round(skill * 1000) / 10;
  return shown > 0 ? "above" : shown < 0 ? "below" : "level";
}

/** One sentence that says what a skill means, in the words of the page. */
export function skillSentence(skill: number): string {
  const v = verdictOf(skill);
  const pct = Math.abs(skill * 100).toFixed(1);
  if (v === "level") return "Level with the constant guess.";
  return v === "above" ? `Its error is ${pct} % lower than the constant guess.` : `Its error is ${pct} % higher than the constant guess.`;
}

/** The position of a chain height in the windows of `size` blocks. A window closes on the block whose number plus one is a multiple of `size`. */
export interface Clock {
  /** Windows closed so far (also the number of the window being filled). */
  closed: number;
  /** Blocks of the window being filled that exist already. */
  done: number;
  of: number;
  /** Blocks still to come before it closes. */
  left: number;
  /** The height of the block that closes the window being filled. */
  closesAt: number;
  /** done / of, 0 to 1. */
  progress: number;
}

export function windowClock(height: number, size = 720): Clock {
  const closed = Math.floor((height + 1) / size);
  const done = (height + 1) % size;
  return { closed, done, of: size, left: size - done, closesAt: (closed + 1) * size - 1, progress: done / size };
}

/** The height of the block that closes window `n`. */
export const closesAtOf = (n: number, size = 720): number => (n + 1) * size - 1;

/** The height of the block that closes the first window that can hold a scored run. */
export function firstClose(ai: Pick<Ai, "first_scored_height" | "window_blocks">): number {
  return closesAtOf(Math.floor(ai.first_scored_height / ai.window_blocks), ai.window_blocks);
}

/**
 * The training steps of a model now: the API's count at its height, plus one for each block won on the table since then (a block trains
 * the model of the table it was won on, from the training start height). A training-only table (ADR 0172) is never mined and takes one step
 * with every block. The blocks are the feed the page already holds.
 */
export function liveSteps(
  m: Pick<AiModel, "table_id" | "version" | "training_only">,
  ai: Pick<Ai, "height" | "training_start_height">,
  blocks: readonly { height: number; table_id: number }[],
): number {
  let extra = 0;
  for (const b of blocks)
    if ((m.training_only || b.table_id === m.table_id) && b.height > ai.height && b.height >= ai.training_start_height) extra += 1;
  return m.version + extra;
}

/** Where the training steps of a model come from, in words. No miner works on a training-only table: the nodes compute its step. */
export function stepsSource(trainingOnly: boolean | undefined): string {
  return trainingOnly ? "One per block of the chain. No block is mined on this table: each node computes the step as it applies the block." : "One per block won on this table.";
}

/** The newest tip known: the API's snapshot or the live feed, whichever is higher. */
export function tipOf(ai: Pick<Ai, "height">, blocks: readonly { height: number }[]): number {
  return Math.max(ai.height, blocks[0]?.height ?? 0);
}

export interface FeedRow {
  height: number;
  tableId: number;
  /** The model's training step number this block made, or null when the block made none (before the training start or no model). */
  step: number | null;
}

/**
 * The latest blocks as training steps. `blocks` is newest first and reaches the tip, so the step a block made is the model's step count now
 * minus the blocks of the same table that came after it.
 */
export function feedRows(
  blocks: readonly { height: number; table_id: number }[],
  stepsNow: ReadonlyMap<number, number>,
  trainingStart: number,
  limit = 12,
): FeedRow[] {
  const newer = new Map<number, number>();
  const rows: FeedRow[] = [];
  for (const b of blocks) {
    const now = stepsNow.get(b.table_id);
    const after = newer.get(b.table_id) ?? 0;
    const trained = now !== undefined && b.height >= trainingStart;
    rows.push({ height: b.height, tableId: b.table_id, step: trained ? now - after : null });
    if (trained) newer.set(b.table_id, after + 1);
    if (rows.length >= limit) break;
  }
  return rows;
}

export type NetworkKind = "mainnet" | "testnet" | "devnet";

/** Which network the API serves, from the node's chain id (1 mainnet, 2 testnet, 3 devnet); null when the node did not say. */
export function networkKind(n: { node: { chain_id: number } | null } | null | undefined): NetworkKind | null {
  switch (n?.node?.chain_id) {
    case 1:
      return "mainnet";
    case 2:
      return "testnet";
    case 3:
      return "devnet";
    default:
      return null;
  }
}

export interface CurvePoint {
  window: number;
  closesAt: number;
  skill: number;
  model: number | null;
  baseline: number | null;
  runs: number;
  version: number;
}

const point = (w: AiWindow, size: number): CurvePoint | null => {
  const skill = skillNumber(w);
  if (skill === null) return null;
  return { window: w.window, closesAt: closesAtOf(w.window, size), skill, model: decimal(w.brier), baseline: decimal(w.baseline_brier), runs: w.scored_runs, version: w.model_version };
};

/** The closed windows of one model with a score, oldest first: the recorded history joined with the window the node still holds. */
export function curveOf(model: AiModel, history: AiHistory | null, size = 720): CurvePoint[] {
  const byWindow = new Map<number, CurvePoint>();
  for (const w of history?.models.find((m) => m.table_id === model.table_id)?.windows ?? []) {
    const p = point(w, size);
    if (p) byWindow.set(p.window, p);
  }
  if (model.last_frozen) {
    const p = point(model.last_frozen, size);
    if (p) byWindow.set(p.window, p);
  }
  return [...byWindow.values()].sort((a, b) => a.window - b.window);
}

export interface WindowSummary {
  window: number;
  closesAt: number;
  /** Models with a scored run in this window. */
  graded: number;
  /** Of those, models whose error is lower than their own constant guess. */
  above: number;
}

/** One line per closed window (newest first): how many models were graded and how many beat their own constant guess. Never a ranking. */
export function windowSummaries(models: readonly AiModel[], history: AiHistory | null, size = 720): WindowSummary[] {
  const by = new Map<number, WindowSummary>();
  for (const m of models) {
    for (const p of curveOf(m, history, size)) {
      const s = by.get(p.window) ?? { window: p.window, closesAt: p.closesAt, graded: 0, above: 0 };
      s.graded += 1;
      if (verdictOf(p.skill) === "above") s.above += 1;
      by.set(p.window, s);
    }
  }
  return [...by.values()].sort((a, b) => b.window - a.window);
}

/** The value all models share, or null when they differ (for K and H, which the API gives per model). */
export function shared(values: readonly number[]): number | null {
  const first = values[0];
  return first !== undefined && values.every((v) => v === first) ? first : null;
}

/** The share of the draw each table has: its weight over the weights of the active tables. Null when the weights add up to nothing. */
export function drawShare(weight: number, all: readonly number[]): number | null {
  const total = all.reduce((n, w) => n + w, 0);
  return total > 0 ? weight / total : null;
}
