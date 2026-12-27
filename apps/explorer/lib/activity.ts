// Per-table activity: which of the registry's tables won the blocks of a window. Pure functions, shared by the
// dashboard, the tables page and the tests.
import { FAMILIES, type Family } from "@swanomaly/ui";

/** The family of a table id (table id / 1000 is the family ordinal, protocol order). */
export function familyOfTable(tableId: number): Family | undefined {
  return FAMILIES[Math.floor(tableId / 1000) - 1];
}

/** The class that sets `--fam` (see shell.css): one colour per group of families, always shown with a label. */
export function famClass(tableId: number): string {
  const g = familyOfTable(tableId)?.group;
  return g ? `fam-${g}` : "fam-none";
}

export interface RegistryTable {
  table_id: number;
  code: string;
  name: string;
  family: string;
  status: string;
  /** Draw weight in the registry, when the page read it: equal weights are what makes a share of 1 in N the fair expectation. */
  weight?: number;
}

export interface Activity {
  tableId: number;
  code: string;
  name: string;
  family: string;
  /** Blocks of the window won on this table. */
  blocks: number;
  /** Share of the window, 0 to 1. */
  share: number;
}

export interface ActivityReport {
  /** Active tables, busiest first, then by code. */
  rows: Activity[];
  /** Blocks in the window, mined ones only (the genesis block is not mined). */
  window: number;
  /** Blocks of the window won on a table the registry does not list as active. */
  elsewhere: number;
}

/** The active tables that are drawn, one entry per table. A table of weight 0 is training only: no block is ever won on it. */
export function drawnTables(tables: readonly RegistryTable[]): RegistryTable[] {
  return [...new Map(tables.filter((t) => t.status === "active" && t.weight !== 0).map((t) => [t.table_id, t] as const)).values()];
}

/** Counts the blocks of a window per active table. The window is whatever the page holds: it is named next to the figures. */
export function tableActivity(tables: readonly RegistryTable[], blocks: readonly { height: number; table_id: number }[]): ActivityReport {
  const mined = blocks.filter((b) => b.height > 0);
  const counts = new Map<number, number>();
  for (const b of mined) counts.set(b.table_id, (counts.get(b.table_id) ?? 0) + 1);
  const active = drawnTables(tables);
  const ids = new Set(active.map((t) => t.table_id));
  const rows = active
    .map((t): Activity => {
      const n = counts.get(t.table_id) ?? 0;
      return { tableId: t.table_id, code: t.code, name: t.name, family: t.family, blocks: n, share: mined.length ? n / mined.length : 0 };
    })
    .sort((a, b) => b.blocks - a.blocks || a.code.localeCompare(b.code));
  const elsewhere = mined.filter((b) => !ids.has(b.table_id)).length;
  return { rows, window: mined.length, elsewhere };
}

/** The distinct active tables in a registry listing (a table with several versions counts once). */
export function activeTables(tables: readonly RegistryTable[]): number {
  return new Set(tables.filter((t) => t.status === "active").map((t) => t.table_id)).size;
}

/** True when two or more drawn tables all carry the same positive draw weight (the registry's own figure). */
export function equalWeights(tables: readonly RegistryTable[]): boolean {
  const w = drawnTables(tables).map((t) => t.weight);
  return w.length > 1 && w.every((x) => x !== undefined && x > 0 && x === w[0]);
}
