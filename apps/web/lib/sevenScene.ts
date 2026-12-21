// Geometry of the home page's scene of the seven launch tables: where each table sits, where the chain runs, and the path a light beam
// follows from the table that was drawn to the new block. Pure numbers, no DOM: the server draws the still scene from them and the browser
// animates the same drawing, so the two always agree. Two frames share the logic: a wide one (desktop) and a tall one (phone).

export type Layout = "wide" | "tall";

export interface Pt {
  x: number;
  y: number;
}

export const VIEW: Readonly<Record<Layout, { w: number; h: number }>> = {
  wide: { w: 1000, h: 600 },
  tall: { w: 560, h: 840 },
};

/** How many blocks of the chain the scene keeps in view. */
export const CHAIN_KEEP = 14;

/** Where the seven tables sit, in the order of the launch list. Wide: an arch. Tall: a snake down the frame. */
export function nodePositions(layout: Layout, count = 7): Pt[] {
  if (layout === "wide") {
    return Array.from({ length: count }, (_, i) => ({ x: 100 + (i * 800) / Math.max(1, count - 1), y: 262 - 140 * Math.sin((Math.PI * i) / Math.max(1, count - 1)) }));
  }
  return Array.from({ length: count }, (_, i) => ({ x: i % 2 === 0 ? 150 : 410, y: 78 + i * 86 }));
}

/** The y of the chain's lane. */
export const LANE_Y: Readonly<Record<Layout, number>> = { wide: 520, tall: 780 };

/** The step between two blocks of the chain, and the x of the newest one. */
export const CELL: Readonly<Record<Layout, { step: number; head: number; size: number }>> = {
  wide: { step: 54, head: 900, size: 30 },
  tall: { step: 33, head: 504, size: 22 },
};

/** The centre of the block at `index` counted from the newest (0 is the newest). */
export function cellCenter(layout: Layout, index: number): Pt {
  const c = CELL[layout];
  return { x: c.head - index * c.step, y: LANE_Y[layout] };
}

/** An S-shaped path from a table to the newest block, to be drawn as a growing line of light. */
export function beamPath(layout: Layout, from: Pt): string {
  const to = cellCenter(layout, 0);
  const start = { x: from.x, y: from.y + 18 };
  const dy = to.y - 18 - start.y;
  const c1 = { x: start.x, y: start.y + dy * 0.55 };
  const c2 = { x: to.x, y: to.y - 18 - dy * 0.55 };
  const f = (n: number) => Math.round(n * 10) / 10;
  return `M ${f(start.x)} ${f(start.y)} C ${f(c1.x)} ${f(c1.y)} ${f(c2.x)} ${f(c2.y)} ${f(to.x)} ${f(to.y - 18)}`;
}

/** The index of a table among the launch list, or -1 when the block was drawn from a table that is not in it. */
export function nodeIndex(ids: readonly number[], tableId: number): number {
  return ids.indexOf(tableId);
}

export interface ChainBlock {
  height: number;
  tableId: number;
}

/** The chain as the scene keeps it: newest first, no duplicate height, at most CHAIN_KEEP blocks. */
export function pushBlock(chain: readonly ChainBlock[], block: ChainBlock): ChainBlock[] {
  if (chain.some((b) => b.height >= block.height)) return chain.slice(0, CHAIN_KEEP);
  return [block, ...chain].slice(0, CHAIN_KEEP);
}

/** The short name written under each table in the scene (the full names are in the gallery). */
export const SCENE_LABEL: Readonly<Record<number, string>> = {
  1003: "Rainfall",
  1004: "Cyclones",
  9001: "Magnetic storm",
  9004: "Radio blackout",
  8006: "Superflare",
  15001: "Market crash",
  23012: "Dimuon bump",
};
