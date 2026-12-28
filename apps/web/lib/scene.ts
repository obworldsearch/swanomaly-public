// The eight groups of families of the simulations, and the two helpers of a live figure. Pure logic, shared by the pages and their tests.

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

const clamp = (v: number, lo: number, hi: number): number => Math.min(hi, Math.max(lo, v));
const easeOutCubic = (t: number): number => 1 - (1 - clamp(t, 0, 1)) ** 3;

/** A figure for display: an unknown value is "Unknown", never 0. */
export function figure(n: number | null | undefined): string {
  return n === null || n === undefined || !Number.isFinite(n) ? "Unknown" : Math.round(n).toLocaleString("en-US");
}

/** Value of a count-up at progress `p` in [0, 1]. */
export function tick(from: number, to: number, p: number): number {
  return Math.round(from + (to - from) * easeOutCubic(p));
}
