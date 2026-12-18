// Pure logic of the home page's live chain scene: which family a table belongs to, where the eight
// clusters and the chain sit, the geometry of a block travelling from its table to the chain, the
// rules that decide whether the scene may animate at all, and the frame-rate governor. No DOM here:
// the static SVG of the server render and the canvas engine read the same numbers, so the still
// image and the live scene show the same composition, and the tests can check it.

export type GroupKey = "earth" | "water" | "space" | "infrastructure" | "energy" | "economy" | "life" | "science";

/** The eight science families, in the order of the protocol's groups. */
export const GROUP_ORDER: readonly GroupKey[] = ["earth", "water", "space", "infrastructure", "energy", "economy", "life", "science"];

/** The design token of each family's colour (`--theme-family-*`). */
export const GROUP_TOKEN: Readonly<Record<GroupKey, string>> = {
  earth: "--theme-family-earth",
  water: "--theme-family-water",
  space: "--theme-family-space",
  infrastructure: "--theme-family-infra",
  energy: "--theme-family-energy",
  economy: "--theme-family-economy",
  life: "--theme-family-life",
  science: "--theme-family-science",
};

/** Short names written next to each cluster (the full names are in the families grid). */
export const GROUP_SHORT: Readonly<Record<GroupKey, string>> = {
  earth: "Earth",
  water: "Water",
  space: "Space",
  infrastructure: "Infrastructure",
  energy: "Energy",
  economy: "Economy",
  life: "Life",
  science: "Science",
};

/** The group of each of the 29 domain families, by protocol ordinal (table id / 1000). A test keeps it equal to `FAMILIES`. */
export const FAMILY_GROUPS: readonly GroupKey[] = [
  "earth", "earth", "water", "water", "earth", "earth", "earth", "space", "space", "energy",
  "infrastructure", "infrastructure", "infrastructure", "infrastructure", "economy", "economy", "life", "life", "life", "energy",
  "energy", "energy", "science", "science", "science", "economy", "infrastructure", "infrastructure", "science",
];

/** The group a table belongs to, or null for an unknown id (the genesis block has no table). */
export function groupOfTable(tableId: number): GroupKey | null {
  if (!Number.isFinite(tableId) || tableId < 1000) return null;
  return FAMILY_GROUPS[Math.floor(tableId / 1000) - 1] ?? null;
}

// ---- Numbers ---------------------------------------------------------------------------------------

export const clamp = (v: number, lo: number, hi: number): number => Math.min(hi, Math.max(lo, v));
export const easeOutCubic = (t: number): number => 1 - (1 - clamp(t, 0, 1)) ** 3;
export const easeInOutCubic = (t: number): number => {
  const p = clamp(t, 0, 1);
  return p < 0.5 ? 4 * p * p * p : 1 - (-2 * p + 2) ** 3 / 2;
};

/** A small seeded generator: the same seed always draws the same sky. */
export function mulberry32(seed: number): () => number {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

/** A figure for display: an unknown value is "Unknown", never 0. */
export function figure(n: number | null | undefined): string {
  return n === null || n === undefined || !Number.isFinite(n) ? "Unknown" : Math.round(n).toLocaleString("en-US");
}

/** Value of a count-up at progress `p` in [0, 1]. */
export function tick(from: number, to: number, p: number): number {
  return Math.round(from + (to - from) * easeOutCubic(p));
}

// ---- Facts derived from the blocks the page holds ------------------------------------------------------

export interface BlockLike {
  height: number;
  table_id: number;
  miner?: string;
  share_count?: number;
  rarity_bits?: string;
}

/** Different winning addresses among the blocks (a lower bound on the miners, not a miner count). */
export function distinctWinners(blocks: readonly BlockLike[]): number | null {
  const real = blocks.filter((b) => b.miner);
  if (real.length === 0) return null;
  return new Set(real.map((b) => b.miner)).size;
}

/** Paid shares carried by the blocks, or null when no block says. */
export function paidShares(blocks: readonly BlockLike[]): number | null {
  const known = blocks.filter((b) => typeof b.share_count === "number");
  if (known.length === 0) return null;
  return known.reduce((n, b) => n + (b.share_count ?? 0), 0);
}

// ---- Layout ----------------------------------------------------------------------------------------

export type Variant = "wide" | "tall";

/** The two stage shapes: the same drawing in a wide frame (desktop) or a tall one (phone). */
export const STAGE: Readonly<Record<Variant, { w: number; h: number }>> = {
  wide: { w: 1000, h: 620 },
  tall: { w: 1000, h: 1180 },
};

/** Cluster centres in stage units (a 1000-unit-wide stage), and the side the label goes on. */
const SLOTS: Readonly<Record<Variant, Readonly<Record<GroupKey, readonly [x: number, y: number]>>>> = {
  wide: {
    earth: [150, 175],
    water: [380, 82],
    space: [610, 190],
    infrastructure: [820, 92],
    energy: [905, 300],
    economy: [700, 385],
    life: [190, 395],
    science: [440, 355],
  },
  // A winding path, not a grid: left, right, far right, back to the middle, out to the left edge, and down, so that the clusters read
  // as one constellation when the stage is tall (a phone). The faint lines of buildLinks follow the same path.
  tall: {
    earth: [240, 125],
    water: [700, 210],
    space: [850, 400],
    infrastructure: [520, 330],
    energy: [170, 540],
    economy: [400, 660],
    life: [820, 760],
    science: [560, 920],
  },
};

export interface TableStar {
  id: number;
  code: string;
}

export interface Star {
  x: number;
  y: number;
  /** Radius in stage units. */
  r: number;
  /** Twinkle phase and speed. */
  phase: number;
  speed: number;
  /** The table this star stands for, when it is one. */
  table: TableStar | null;
}

export interface Cluster {
  group: GroupKey;
  cx: number;
  cy: number;
  /** Radius of the cluster in stage units. */
  radius: number;
  active: boolean;
  stars: Star[];
  /** Pairs of star indices joined by a faint line. */
  edges: Array<[number, number]>;
}

export interface Chain {
  /** Baseline of the chain, stage units. */
  y: number;
  /** Where the newest block rests. */
  headX: number;
  /** Distance between two blocks. */
  gap: number;
}

/** A faint line joining two clusters, from the rim of one to the rim of the other (stage units). */
export interface ClusterLink {
  a: number;
  b: number;
  x1: number;
  y1: number;
  x2: number;
  y2: number;
}

export interface Scene {
  variant: Variant;
  w: number;
  h: number;
  clusters: Cluster[];
  chain: Chain;
  /** The constellation lines between clusters: only the tall stage has them (the wide one is already read as a map). */
  links: ClusterLink[];
}

/**
 * The lines that make the clusters read as one constellation: each cluster to the next along the path of GROUP_ORDER, and
 * each cluster to its nearest neighbour that is not already joined, when that one is close. Pure and deterministic.
 */
export function buildLinks(clusters: readonly Cluster[]): ClusterLink[] {
  const seen = new Set<string>();
  const out: ClusterLink[] = [];
  const add = (a: number, b: number) => {
    const key = a < b ? `${a}-${b}` : `${b}-${a}`;
    if (seen.has(key)) return;
    seen.add(key);
    const p = clusters[a]!;
    const q = clusters[b]!;
    const dx = q.cx - p.cx;
    const dy = q.cy - p.cy;
    const d = Math.hypot(dx, dy) || 1;
    const ux = dx / d;
    const uy = dy / d;
    out.push({ a, b, x1: p.cx + ux * p.radius * 0.8, y1: p.cy + uy * p.radius * 0.8, x2: q.cx - ux * q.radius * 0.8, y2: q.cy - uy * q.radius * 0.8 });
  };
  for (let i = 0; i + 1 < clusters.length; i++) add(i, i + 1);
  clusters.forEach((c, i) => {
    let best = -1;
    let bd = 360 * 360;
    clusters.forEach((o, j) => {
      if (j === i) return;
      const k = (o.cx - c.cx) ** 2 + (o.cy - c.cy) ** 2;
      const key = i < j ? `${i}-${j}` : `${j}-${i}`;
      if (k < bd && !seen.has(key)) {
        bd = k;
        best = j;
      }
    });
    if (best >= 0) add(i, best);
  });
  return out;
}

/** The tables in play by group; a group with none is drawn dim and called "prepared". */
export type TablesByGroup = Partial<Record<GroupKey, TableStar[]>>;

export function tablesByGroup(tables: ReadonlyArray<{ id: number; code: string }>): TablesByGroup {
  const out: TablesByGroup = {};
  for (const t of tables) {
    const g = groupOfTable(t.id);
    if (!g) continue;
    (out[g] ??= []).push({ id: t.id, code: t.code });
  }
  return out;
}

function buildCluster(group: GroupKey, index: number, cx: number, cy: number, radius: number, tables: TableStar[]): Cluster {
  const rand = mulberry32(7919 * (index + 1));
  const stars: Star[] = [];
  const spread = (k: number, n: number) => {
    // A golden-angle spiral keeps stars apart, with a little jitter so it does not read as a flower.
    const a = k * 2.399963 + rand() * 0.5;
    const d = radius * Math.sqrt((k + 0.6) / (n + 0.6)) * (0.9 + rand() * 0.2);
    return [Math.cos(a) * d, Math.sin(a) * d] as const;
  };
  const total = 15 + tables.length * 2;
  const tableAt = new Map<number, TableStar>();
  // Spread the tables' stars across the cluster, not all at the centre.
  tables.forEach((t, i) => tableAt.set(Math.floor(((i + 0.5) / tables.length) * (total - 3)) + 2, t));
  for (let k = 0; k < total; k++) {
    const [dx, dy] = spread(k, total);
    const table = tableAt.get(k) ?? null;
    stars.push({
      x: cx + dx,
      y: cy + dy,
      r: table ? 4.6 : 1.1 + rand() * 1.5,
      phase: rand() * Math.PI * 2,
      speed: 0.6 + rand() * 1.4,
      table,
    });
  }
  const edges: Array<[number, number]> = [];
  const seen = new Set<string>();
  stars.forEach((s, i) => {
    const near = stars
      .map((o, j) => ({ j, d: (o.x - s.x) ** 2 + (o.y - s.y) ** 2 }))
      .filter((o) => o.j !== i)
      .sort((p, q) => p.d - q.d)
      .slice(0, i % 3 === 0 ? 3 : 2);
    for (const { j } of near) {
      const key = i < j ? `${i}-${j}` : `${j}-${i}`;
      if (!seen.has(key)) {
        seen.add(key);
        edges.push([i, j]);
      }
    }
  });
  return { group, cx, cy, radius, active: tables.length > 0, stars, edges };
}

/** The whole scene in stage units for a variant and the tables in play. Deterministic. */
export function buildScene(variant: Variant, tables: TablesByGroup): Scene {
  const { w, h } = STAGE[variant];
  const slots = SLOTS[variant];
  const clusters = GROUP_ORDER.map((g, i) => {
    const [cx, cy] = slots[g];
    const list = tables[g] ?? [];
    const radius = (variant === "wide" ? 62 : 92) + Math.min(list.length, 4) * (variant === "wide" ? 4 : 6);
    return buildCluster(g, i, cx, cy, radius, list);
  });
  const chain: Chain = variant === "wide" ? { y: h - 58, headX: w * 0.68, gap: 62 } : { y: h - 70, headX: w * 0.66, gap: 82 };
  return { variant, w, h, clusters, chain, links: variant === "tall" ? buildLinks(clusters) : [] };
}

/** The star a block of this table leaves from: the star of its table, else the cluster's brightest star. */
export function originOf(scene: Scene, tableId: number): { x: number; y: number; group: GroupKey } | null {
  const g = groupOfTable(tableId);
  if (!g) return null;
  const c = scene.clusters.find((k) => k.group === g);
  if (!c) return null;
  const star = c.stars.find((s) => s.table?.id === tableId) ?? c.stars.find((s) => s.table) ?? c.stars[0];
  return star ? { x: star.x, y: star.y, group: g } : null;
}

/** A point on the quadratic curve p0 -> p2 bent toward p1. */
export function bezier(p0: readonly [number, number], p1: readonly [number, number], p2: readonly [number, number], t: number): [number, number] {
  const u = 1 - t;
  return [u * u * p0[0] + 2 * u * t * p1[0] + t * t * p2[0], u * u * p0[1] + 2 * u * t * p1[1] + t * t * p2[1]];
}

/** The control point of a travelling light: halfway, lifted away from the chain so the path arcs. */
export function controlPoint(from: readonly [number, number], to: readonly [number, number]): [number, number] {
  const mx = (from[0] + to[0]) / 2;
  const my = (from[1] + to[1]) / 2;
  const dx = to[0] - from[0];
  const dy = to[1] - from[1];
  const len = Math.hypot(dx, dy) || 1;
  // Perpendicular, on the side away from the bottom of the stage.
  let nx = -dy / len;
  let ny = dx / len;
  if (ny > 0) {
    nx = -nx;
    ny = -ny;
  }
  return [mx + nx * len * 0.28, my + ny * len * 0.28];
}

/** Where the node `i` of the chain (0 is the newest) sits, with `shift` in [0, 1] while the chain slides on. */
export function chainX(chain: Chain, i: number, shift = 0): number {
  return chain.headX - (i - shift) * chain.gap;
}

/** Watches the frame times; says "slow" when the scene cannot hold about 25 frames per second, so it can fall back to the still image. */
export class FrameGovernor {
  private n = 0;
  private sum = 0;
  private strikes = 0;
  private skipped = 0;
  private readonly window: number;
  private readonly limitMs: number;
  private readonly warmup: number;

  constructor(window = 90, limitMs = 40, warmup = 24) {
    this.window = window;
    this.limitMs = limitMs;
    this.warmup = warmup;
  }

  /** Feeds one frame time in ms; returns true once the scene should drop to the still image. */
  push(dt: number): boolean {
    if (this.skipped < this.warmup) {
      this.skipped += 1;
      return false;
    }
    // A hidden tab or a stall is not the scene's fault: ignore very long frames.
    if (dt > 250) return false;
    this.n += 1;
    this.sum += dt;
    if (this.n < this.window) return false;
    const mean = this.sum / this.n;
    this.n = 0;
    this.sum = 0;
    this.strikes = mean > this.limitMs ? this.strikes + 1 : 0;
    return this.strikes >= 2;
  }
}
