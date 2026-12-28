// Small words and numbers shared by the pages (server and browser): amounts of SWNM, percentages, shortened addresses.
import type { SceneBlock } from "@swanomaly/ui/stage";
import { simOf, type SimInfo } from "@swanomaly/ui/stage/sims";

import { type ChainPack, settled } from "./pack.ts";
import { utc } from "./time.ts";

/** Cygnets in one SWNM. */
export const COIN = 1e8;
export const fixed = (n: number, d: number): string => n.toLocaleString("en-US", { minimumFractionDigits: d, maximumFractionDigits: d });
export const count = (n: number): string => Math.round(n).toLocaleString("en-US");
/** An amount in cygnets, as SWNM. */
export const coin = (cygnets: number, d = 2): string => fixed(cygnets / COIN, d);
/** A part of 1, as a percentage. */
export const share = (v: number, d = 1): string => `${fixed(100 * v, d)} %`;
export const plural = (n: number, word: string): string => `${count(n)} ${word}${n === 1 ? "" : word.endsWith("s") ? "es" : "s"}`;
export const midAddress = (a: string): string => (a.length > 18 ? `${a.slice(0, 9)}…${a.slice(-6)}` : a);
export const endAddress = (a: string): string => `…${a.slice(-6)}`;

export interface Registered {
  table_id: number;
  code: string;
  name: string;
}
export type Registry = readonly Registered[];
export const simIn = (registry: Registry, id: number): SimInfo => simOf(id, registry.find((t) => t.table_id === id) ?? null);

/** Blocks drawn in the 3D chain: the latest ones, enough to see its shape and few enough for a phone. */
export const DRAWN = 1_500;

/** The blocks of a pack as the 3D scenes read them. */
export function sceneBlocks(p: ChainPack, registry: Registry, most = DRAWN): SceneBlock[] {
  const at = settled(p);
  const names = new Map<number, SimInfo>();
  const sim = (id: number) => {
    let s = names.get(id);
    if (!s) {
      s = simIn(registry, id);
      names.set(id, s);
    }
    return s;
  };
  const from = Math.max(0, p.id.length - most);
  return p.id.slice(from).map((id, k) => {
    const i = from + k;
    const s = sim(id);
    return { h: p.from + i, g: s.group, id, name: s.name, shares: p.s[i]!, when: utc(at[i]!) };
  });
}

/** Tables a block can be drawn from now: active, with some weight. A training-only table is active with a weight of 0. */
export const inDraw = <T extends { status: string; weight: number; sponsored_weight: number }>(tables: readonly T[] | null): T[] =>
  (tables ?? []).filter((t) => t.status === "active" && t.weight + t.sponsored_weight > 0);
