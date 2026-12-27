// The AI trained by the miner's work, as the screens show it. Pure and unit-tested: the API's answer (GET /v1/ai, and GET /v1/ai/history when
// the server has it) goes in, a plain description of each model comes out. Every figure is the API's; nothing is invented, and a model
// that has no closed window yet says so instead of showing a number. The score is a measurement on runs the model never trained on
// against a constant guess: it changes nothing that is accepted or paid.

/** One held-out window as the API serves it. Scores are decimals with six digits, as text. */
export interface AiWindow {
  window: number;
  first_version: number;
  model_version: number;
  scored_runs: number;
  brier: string | null;
  baseline_brier: string | null;
  skill: string | null;
}

export interface AiModel {
  table_id: number;
  code: string;
  /** Training steps applied so far: one per block won on this table, or one per block of the chain for a training-only task. */
  version: number;
  /** Draw weight 0: no block is mined on it. */
  training_only: boolean;
  task_version: number;
  k: number;
  h: number;
  model_hash: string;
  open_window: AiWindow | null;
  last_frozen: AiWindow | null;
}

export interface AiSnapshot {
  height: number;
  training_start_height: number;
  window_blocks: number;
  first_scored_height: number;
  models: AiModel[];
}

export interface AiHistoryModel {
  table_id: number;
  code: string;
  windows: AiWindow[];
}

export interface AiHistory {
  recorded_from_height: number | null;
  window_blocks: number;
  models: AiHistoryModel[];
}

/** What the core's `ai` command answers: the snapshot and, when the API has it, the history of closed windows (else null). */
export interface AiData {
  ai: AiSnapshot;
  history: AiHistory | null;
}

const isObj = (v: unknown): v is Record<string, unknown> => typeof v === "object" && v !== null && !Array.isArray(v);
const num = (v: unknown): number | null => (typeof v === "number" && Number.isFinite(v) ? v : null);
const text = (v: unknown): string | null => (typeof v === "string" ? v : null);

function parseWindow(v: unknown): AiWindow | null {
  if (!isObj(v)) return null;
  const window = num(v.window);
  const runs = num(v.scored_runs);
  if (window === null || runs === null) return null;
  return {
    window,
    first_version: num(v.first_version) ?? 0,
    model_version: num(v.model_version) ?? 0,
    scored_runs: runs,
    brier: text(v.brier),
    baseline_brier: text(v.baseline_brier),
    skill: text(v.skill),
  };
}

/** Reads the answer of the core. Anything that is not the expected shape is refused whole (null), never half-read. */
export function parseAiData(v: unknown): AiData | null {
  if (!isObj(v) || !isObj(v.ai) || !Array.isArray(v.ai.models)) return null;
  const a = v.ai;
  const height = num(a.height);
  const window_blocks = num(a.window_blocks);
  if (height === null || window_blocks === null || window_blocks <= 0) return null;
  const models: AiModel[] = [];
  for (const m of a.models as unknown[]) {
    if (!isObj(m)) return null;
    const table_id = num(m.table_id);
    const version = num(m.version);
    if (table_id === null || version === null) return null;
    models.push({
      table_id,
      code: text(m.code) ?? "",
      version,
      training_only: m.training_only === true,
      task_version: num(m.task_version) ?? 0,
      k: num(m.k) ?? 0,
      h: num(m.h) ?? 0,
      model_hash: text(m.model_hash) ?? "",
      open_window: parseWindow(m.open_window),
      last_frozen: parseWindow(m.last_frozen),
    });
  }
  let history: AiHistory | null = null;
  if (isObj(v.history) && Array.isArray(v.history.models)) {
    const hm: AiHistoryModel[] = [];
    for (const m of v.history.models as unknown[]) {
      if (!isObj(m) || num(m.table_id) === null || !Array.isArray(m.windows)) continue;
      const windows = m.windows.map(parseWindow).filter((w): w is AiWindow => w !== null);
      windows.sort((x, y) => x.window - y.window);
      hm.push({ table_id: m.table_id as number, code: text(m.code) ?? "", windows });
    }
    history = { recorded_from_height: num(v.history.recorded_from_height), window_blocks: num(v.history.window_blocks) ?? window_blocks, models: hm };
  }
  return {
    ai: { height, training_start_height: num(a.training_start_height) ?? 0, window_blocks, first_scored_height: num(a.first_scored_height) ?? 0, models },
    history,
  };
}

export function modelOf(data: AiData | null, tableId: number | null): AiModel | null {
  if (!data || tableId === null) return null;
  return data.ai.models.find((m) => m.table_id === tableId) ?? null;
}

/** A six-digit decimal text ("0.653123", "-0.120000") as a number, only for placing a mark on a gauge. `null` for anything else. */
export function scoreValue(s: string | null): number | null {
  if (s === null || !/^-?\d+(\.\d+)?$/.test(s)) return null;
  const n = Number(s);
  return Number.isFinite(n) ? n : null;
}

/**
 * A score shown with a sign and three decimals, by rounding the text half away from zero (no floating-point surprises): "+0.653", "-0.120", "0.000".
 * `null` stays unknown, never 0.
 */
export function formatScore(s: string | null): string | null {
  if (s === null || !/^-?\d+(\.\d+)?$/.test(s)) return null;
  const negative = s.startsWith("-");
  const [whole = "0", frac = ""] = (negative ? s.slice(1) : s).split(".");
  const digits = (frac + "0000").slice(0, 4);
  let milli = Number(whole) * 1000 + Number(digits.slice(0, 3));
  if (Number(digits[3]) >= 5) milli += 1;
  const out = `${Math.floor(milli / 1000)}.${String(milli % 1000).padStart(3, "0")}`;
  if (milli === 0) return "0.000";
  return `${negative ? "-" : "+"}${out}`;
}

export type SkillVerdict = "above" | "level" | "below";

/** The plain reading of a skill score: above the constant guess, level with it, or below it. `null` while there is no score. */
export function skillVerdict(skill: string | null): SkillVerdict | null {
  const f = formatScore(skill);
  if (f === null) return null;
  if (f === "0.000") return "level";
  return f.startsWith("+") ? "above" : "below";
}

export const VERDICT_TEXT: Record<SkillVerdict, string> = {
  above: "Above the constant guess",
  level: "Level with the constant guess",
  below: "Below the constant guess",
};

export type ModelPhase =
  /** The chain's models are not published by this node yet, or none exists for this table. */
  | "unavailable"
  /** The tip is before the height from which blocks train the models. */
  | "before-training"
  /** Training, and no window has closed yet: waiting for the first score. */
  | "waiting-first-window"
  /** A window closed with no held-out run scored in it. */
  | "closed-without-runs"
  /** At least one closed window has a score. */
  | "scored";

export function phaseOf(data: AiData | null, model: AiModel | null): ModelPhase {
  if (!data || !model) return "unavailable";
  if (data.ai.height < data.ai.training_start_height) return "before-training";
  const f = model.last_frozen;
  if (!f) return "waiting-first-window";
  return scoreValue(f.skill) === null ? "closed-without-runs" : "scored";
}

export interface WindowProgress {
  /** The number of the window being filled (height / window size). */
  window: number;
  /** Blocks of it already mined, this block included. */
  inWindow: number;
  of: number;
  /** 0 to 1. */
  fraction: number;
  /** Blocks left until the window closes. */
  left: number;
}

/** Where the tip is in its scoring window: a window is `windowBlocks` blocks, closing when (height + 1) is a multiple of it (the chain's rule). */
export function windowProgress(height: number, windowBlocks: number): WindowProgress {
  const of = Math.max(1, Math.floor(windowBlocks));
  const inWindow = (Math.max(0, Math.floor(height)) % of) + 1;
  return { window: Math.floor(height / of), inWindow, of, fraction: inWindow / of, left: of - inWindow };
}

/** The sentence that says where a model stands, in plain words and without a promise. */
export function phaseSentence(phase: ModelPhase, data: AiData | null, model: AiModel | null): { title: string; body: string } {
  switch (phase) {
    case "unavailable":
      return { title: "Not reported yet", body: "The network did not report a model for this table. It appears here as soon as the public API does." };
    case "before-training":
      return {
        title: "Training has not started",
        body: data ? `Blocks start training the models at block ${data.ai.training_start_height.toLocaleString("en-US")}. The chain is at block ${data.ai.height.toLocaleString("en-US")}.` : "Blocks start training the models at a set height.",
      };
    case "waiting-first-window":
      return {
        title: "Waiting for the first window",
        body: `The model is scored every ${data ? data.ai.window_blocks.toLocaleString("en-US") : "720"} blocks on records it never trained on. The first score appears when the first window closes.`,
      };
    case "closed-without-runs":
      return { title: "The last window had no scored run", body: "A window closed before any held-out run could be scored in it, so there is no score to show for it. The next window will have one." };
    case "scored":
      return {
        title: "Scored on records it never trained on",
        body: `Last closed window: window ${model?.last_frozen?.window.toLocaleString("en-US") ?? ""}, ${model?.last_frozen?.scored_runs.toLocaleString("en-US") ?? ""} held-out runs.`,
      };
  }
}

/** The skill of each closed window of a table, oldest first, for the trend line. Only windows with a score; empty without a history. */
export function skillSeries(data: AiData | null, tableId: number): Array<{ window: number; skill: number }> {
  const out: Array<{ window: number; skill: number }> = [];
  const hist = data?.history?.models.find((m) => m.table_id === tableId)?.windows ?? [];
  for (const w of hist) {
    const v = scoreValue(w.skill);
    if (v !== null) out.push({ window: w.window, skill: v });
  }
  // Without a history the chain still serves the last closed window of the model.
  if (out.length === 0) {
    const f = modelOf(data, tableId)?.last_frozen;
    const v = f ? scoreValue(f.skill) : null;
    if (f && v !== null) out.push({ window: f.window, skill: v });
  }
  return out;
}

/** The gauge runs from GAUGE_MIN (clearly below the constant guess) to 1 (perfect); 0 is the constant guess. */
export const GAUGE_MIN = -0.5;

/** Position of a skill on the gauge as a fraction 0..1 from the left; a skill outside the range sits on its end. */
export function gaugePosition(skill: number): number {
  const clamped = Math.max(GAUGE_MIN, Math.min(1, skill));
  return (clamped - GAUGE_MIN) / (1 - GAUGE_MIN);
}

/** What the miner's own blocks did for each table: the blocks it won on a table are that many training steps of that model. */
export interface Contribution {
  /** Blocks won on the table, within what was read. */
  blocks: number;
  /** True when the list read was full, so the real count may be higher. */
  atLeast: boolean;
}

/** Page size of the rewards the core reads (`earnings`): a full page means there may be more. */
export const REWARDS_PAGE = 100;

export function contributionByTable(blocks: ReadonlyArray<{ table_id: number }> | null): Map<number, Contribution> | null {
  if (!blocks) return null;
  const atLeast = blocks.length >= REWARDS_PAGE;
  const out = new Map<number, Contribution>();
  for (const b of blocks) {
    const c = out.get(b.table_id) ?? { blocks: 0, atLeast };
    c.blocks += 1;
    out.set(b.table_id, c);
  }
  return out;
}

/** "3 training steps" / "1 training step", for the contribution line. */
export function stepsText(n: number): string {
  return `${n.toLocaleString("en-US")} training step${n === 1 ? "" : "s"}`;
}

/** How many of the models listed have a score today, for the overview line. */
export function scoredCount(data: AiData | null, ids: readonly number[]): number {
  return ids.filter((id) => phaseOf(data, modelOf(data, id)) === "scored").length;
}

/** The sentence about the person's own blocks on a table. `loaded` is false until the rewards have been read, so nothing is claimed early. */
export function contributionText(c: Contribution | undefined | null, loaded: boolean): string {
  if (!loaded) return "Reading your blocks";
  if (!c || c.blocks === 0) return "No block of yours on this table yet. Each block won here adds one training step, computed by full nodes.";
  return `${stepsText(c.blocks)} came from your blocks${c.atLeast ? " (at least: only your latest blocks were read)" : ""}.`;
}
