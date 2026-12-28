// The AI models and their real weights, as the chain holds them.
import { type AiModel, createClient } from "@swanomaly/sdk";

import { skillNumber } from "./ai.ts";
import { serverFetch } from "./api.ts";
import { pooled, remember } from "@swanomaly/ui/remember";
import type { ModelLite } from "./scene-data.ts";

export interface ModelRead {
  model: AiModel;
  dim: number;
  hidden: number;
  weights: number[];
  hash: string;
}

export interface ModelsRead {
  height: number;
  window: number;
  /** Number of the first window that can hold a graded answer. */
  firstWindow: number;
  models: ModelRead[];
}

export const readModels = remember<ModelsRead>(20_000, async () => {
  const baseUrl = process.env.SWANOMALY_API ?? process.env.SWANOMALY_PUBLIC_API ?? "http://127.0.0.1:38550";
  const client = createClient({ baseUrl, fetch: serverFetch });
  const ai = await client.ai();
  const weights = await pooled(ai.models, 4, (m) => client.aiWeights(m.table_id));
  const models = ai.models.flatMap((model, i): ModelRead[] => {
    const w = weights[i];
    return w ? [{ model, dim: w.dim, hidden: w.hidden, weights: w.weights.map(Number), hash: w.model_hash }] : [];
  });
  models.sort((a, b) => a.model.table_id - b.model.table_id);
  return { height: ai.height, window: ai.window_blocks, firstWindow: Math.floor(ai.first_scored_height / ai.window_blocks), models };
});

/** The models as the pages and the 3D scene read them. A model whose table is no longer drawn, and is not trained by every block, is paused. */
export function liteModels(ai: ModelsRead, tables: readonly { table_id: number; status: string }[] | null): ModelLite[] {
  return ai.models.map(({ model: m, dim, hidden, weights }) => ({
    id: m.table_id,
    code: m.code,
    lessons: m.version,
    skill: skillNumber(m.open_window) ?? skillNumber(m.last_frozen),
    dim,
    hidden,
    weights: weights.map((w) => Number(w.toPrecision(4))),
    paused: !m.training_only && tables !== null && tables.find((t) => t.table_id === m.table_id)?.status !== "active",
  }));
}
