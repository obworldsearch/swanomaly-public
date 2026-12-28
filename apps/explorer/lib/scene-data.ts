// What the 3D scenes need, made from the same records the pages print. Shared by the server and the browser.
import type { SceneModel, ScenePerson } from "@swanomaly/ui/stage";
import { simOf } from "@swanomaly/ui/stage/sims";

import type { Wallet } from "./wallets.ts";
import { coin, count, endAddress, midAddress, plural, share } from "./view.ts";

/** Spheres drawn: the largest balances. The table lists every address. */
export const SPHERES = 300;

export type PeopleInput = Pick<Wallet, "address" | "balance" | "won">;

export function scenePeople(list: readonly PeopleInput[], held = list.reduce((s, a) => s + a.balance, 0)): ScenePerson[] {
  return list.slice(0, SPHERES).map((a, i) => ({
    address: a.address,
    value: a.balance,
    title: midAddress(a.address),
    lines: [`${coin(a.balance)} SWNM`, `${plural(a.won, "block")} won`],
    ...(i < 4 && held > 0 ? { label: `${share(a.balance / held, 0)}  ${endAddress(a.address)}` } : {}),
  }));
}

export interface ModelLite {
  id: number;
  code: string;
  lessons: number;
  /** Skill of the open window, a part of 1; null when nothing is graded. */
  skill: number | null;
  dim: number;
  hidden: number;
  weights: number[];
  /** Its table left the draw: it gets no lesson now. */
  paused: boolean;
}

export const sceneModels = (list: readonly ModelLite[]): SceneModel[] =>
  list.map((m) => {
    const s = simOf(m.id, { code: m.code, name: simOf(m.id).name });
    return {
      code: m.code,
      name: s.name,
      short: s.short,
      group: s.group,
      weights: { dim: m.dim, hidden: m.hidden, weights: m.weights },
      lines: [`${count(m.weights.length)} weights, ${plural(m.lessons, "lesson")}`, m.skill === null ? "Not graded" : `Skill so far ${m.skill >= 0 ? "+" : ""}${share(m.skill)}`],
      dim: m.paused,
    };
  });
