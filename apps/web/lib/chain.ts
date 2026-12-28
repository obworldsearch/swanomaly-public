// What the pages and their 3D scenes read from the public chain, kept in the memory of this server for a few seconds and shared by its
// visitors. A read that fails gives null: the page leaves the figure out and the scene falls back to a shape that needs no data.
import { type AiModel, type Block, createClient, networkHistory, type Table } from "@swanomaly/sdk";
import { pooled, remember } from "@swanomaly/ui/remember";
import type { SceneBlock, SceneModel, ScenePerson, SceneStar } from "@swanomaly/ui/stage";
import { simOf } from "@swanomaly/ui/stage/sims";

import { decimal } from "./ai.ts";
import { serverFetch } from "./api.ts";
import { companion } from "./site.ts";

const base = () => process.env.SWANOMALY_API ?? process.env.SWANOMALY_PUBLIC_API ?? "http://127.0.0.1:38550";
const client = () => createClient({ baseUrl: base(), fetch: serverFetch });

/** Blocks the scenes draw. */
export const DRAWN = 300;

/** The latest blocks, newest first. */
export const readBlocks = remember<Block[]>(10_000, async () => {
  const first = await client().blocks({ limit: 100 });
  const tip = first[0]?.height ?? 0;
  const older = await pooled([100, 200], 2, (back) => (tip - back >= 0 ? client().blocks({ limit: 100, before: tip - back + 1 }) : Promise.resolve([])));
  return [...first, ...older.flatMap((p) => p ?? [])].slice(0, DRAWN);
});

export const readTables = remember<Table[]>(60_000, () => client().tables());

/** Tables a block can be drawn from now: active, with some weight. A training-only table is active with a weight of 0. */
export const inDraw = (tables: readonly Table[]): Table[] => tables.filter((t) => t.status === "active" && t.weight + t.sponsored_weight > 0);

/** How many addresses the chain has seen. */
export const readAddresses = remember<number>(30_000, async () => (await networkHistory(base(), { points: 2, fetch: serverFetch })).total);

interface Weighed {
  model: AiModel;
  dim: number;
  hidden: number;
  weights: number[];
}
export interface ModelsNow {
  height: number;
  window: number;
  list: Weighed[];
}
/** The models with their real weights. */
export const readModels = remember<ModelsNow>(20_000, async () => {
  const c = client();
  const ai = await c.ai();
  const weights = await pooled(ai.models, 4, (m) => c.aiWeights(m.table_id));
  const list = ai.models.flatMap((model, i): Weighed[] => {
    const w = weights[i];
    return w ? [{ model, dim: w.dim, hidden: w.hidden, weights: w.weights.map((x) => Number(Number(x).toPrecision(4))) }] : [];
  });
  list.sort((a, b) => a.model.table_id - b.model.table_id);
  return { height: ai.height, window: ai.window_blocks, list };
});

/** The stars of the research programme, as the explorer serves them; empty when it does not answer. */
export const readStars = remember<SceneStar[]>(1_800_000, async () => {
  const r = await fetch(`${process.env.SWANOMALY_EXPLORER_API ?? companion("explorer")}/research/sky.json`, { cache: "no-store", signal: AbortSignal.timeout(15_000) });
  if (!r.ok) throw new Error(`sky: ${r.status}`);
  return (await r.json()) as SceneStar[];
});

const n = (x: number) => x.toLocaleString("en-US");
const utc = (s: number) => `${new Date(s * 1000).toISOString().slice(0, 16).replace("T", " ")} UTC`;

export function sceneBlocks(blocks: readonly Block[], tables: readonly Table[] | null): SceneBlock[] {
  return [...blocks].reverse().map((b) => {
    const s = simOf(b.table_id, tables?.find((t) => t.table_id === b.table_id) ?? null);
    return { h: b.height, g: s.group, id: b.table_id, name: s.name, shares: b.share_count, when: utc(b.timestamp) };
  });
}

/** One sphere per address, all of the same size: how many take part, and nothing about who holds what. */
export const sceneCrowd = (addresses: number): ScenePerson[] =>
  Array.from({ length: Math.min(300, addresses) }, () => ({ address: "", value: 1e8, title: "An address on the chain", lines: ["The explorer lists them all"] }));

export const sceneModels = (now: ModelsNow, tables: readonly Table[] | null): SceneModel[] =>
  now.list.map(({ model: m, dim, hidden, weights }) => {
    const s = simOf(m.table_id, { code: m.code, name: simOf(m.table_id).name });
    const skill = decimal(m.last_frozen?.skill) ?? decimal(m.open_window?.skill);
    const paused = !m.training_only && tables !== null && tables.find((t) => t.table_id === m.table_id)?.status !== "active";
    return {
      code: m.code,
      name: s.name,
      short: s.short,
      group: s.group,
      weights: { dim, hidden, weights },
      lines: [`${n(weights.length)} weights, ${n(m.version)} ${m.version === 1 ? "lesson" : "lessons"}`, skill === null ? "Not graded" : `Skill ${m.last_frozen?.skill ? "" : "so far "}${skill >= 0 ? "+" : ""}${(skill * 100).toFixed(1)} %`],
      dim: paused,
    };
  });
