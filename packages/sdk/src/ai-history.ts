// The held-out windows that have closed, one list per model (GET /v1/ai/history). The chain keeps only the last closed window of each
// model, so the API records each one as it closes. A server without the endpoint answers 404: the client then returns null and a page
// shows the last closed window only.
import type { AiWindow } from "./index.ts";

/** The closed windows of one table's model, oldest first. */
export interface AiHistoryModel {
  table_id: number;
  /** Table code, empty when the registry does not list it. */
  code: string;
  windows: AiWindow[];
}

export interface AiHistory {
  /** The chain height when the API began recording: a window that closed before it is not in the list. Null when nothing was recorded yet. */
  recorded_from_height: number | null;
  /** True when the record survives a restart of the API. */
  persisted: boolean;
  /** Blocks in a window. */
  window_blocks: number;
  models: AiHistoryModel[];
}

const isRecord = (v: unknown): v is Record<string, unknown> => typeof v === "object" && v !== null && !Array.isArray(v);

/** Checks the shape of an answer; anything else is refused whole (null), never half-read. */
export function parseAiHistory(v: unknown): AiHistory | null {
  if (!isRecord(v) || !Array.isArray(v.models)) return null;
  const size = v.window_blocks;
  if (typeof size !== "number" || !Number.isFinite(size) || size <= 0) return null;
  const from = v.recorded_from_height;
  if (from !== null && from !== undefined && typeof from !== "number") return null;
  const models: AiHistoryModel[] = [];
  for (const m of v.models) {
    if (!isRecord(m) || typeof m.table_id !== "number" || !Array.isArray(m.windows)) return null;
    const windows: AiWindow[] = [];
    for (const w of m.windows) {
      if (!isRecord(w) || typeof w.window !== "number" || typeof w.scored_runs !== "number") return null;
      windows.push({
        window: w.window,
        first_version: Number(w.first_version ?? 0),
        model_version: Number(w.model_version ?? 0),
        scored_runs: w.scored_runs,
        brier: typeof w.brier === "string" ? w.brier : null,
        baseline_brier: typeof w.baseline_brier === "string" ? w.baseline_brier : null,
        skill: typeof w.skill === "string" ? w.skill : null,
      });
    }
    windows.sort((a, b) => a.window - b.window);
    models.push({ table_id: m.table_id, code: typeof m.code === "string" ? m.code : "", windows });
  }
  return { recorded_from_height: typeof from === "number" ? from : null, persisted: v.persisted === true, window_blocks: size, models };
}

/** Reads the history from an API origin. Null when the server has no such endpoint or does not answer. */
export async function fetchAiHistory(baseUrl: string, doFetch: typeof fetch = globalThis.fetch.bind(globalThis)): Promise<AiHistory | null> {
  try {
    const r = await doFetch(baseUrl.replace(/\/+$/, "") + "/v1/ai/history", { method: "GET", headers: { accept: "application/json" } });
    if (!r.ok) return null;
    return parseAiHistory(JSON.parse(await r.text()));
  } catch {
    return null;
  }
}
