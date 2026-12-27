// The table being mined, with the colour and the label of its science family (design tokens: `family-*`, always with text).
import { FAMILIES, type Family } from "@swanomaly/ui";

import { type LaunchTable, launchTable } from "./launch-tables.ts";

/** The token names of the eight family colours: the group "infrastructure" is `infra` in the tokens. */
const TOKEN: Record<Family["group"], string> = {
  earth: "earth",
  water: "water",
  space: "space",
  infrastructure: "infra",
  energy: "energy",
  economy: "economy",
  life: "life",
  science: "science",
};

export const GROUPS = Object.keys(TOKEN) as Array<Family["group"]>;

/** CSS variable of the family colour of a group, for `color`, `background` and `border-color`. */
export function familyColor(group: Family["group"]): string {
  return `var(--theme-family-${TOKEN[group]})`;
}

export interface TableInfo {
  tableId: number;
  version: number;
  family: Family | null;
  /** The launch table (mainnet), when the id is one of the mined launch tables. */
  launch: LaunchTable | null;
  /** "Extreme rainfall" for a launch table, else the family ("Hydrology and water"), else "Table 2011". */
  name: string;
  /** The code and the table id: "ATM-03 · table 1003" for a launch table, "HYD · table 3011" for another. */
  code: string;
}

/** Family of a table id (ordinal = id / 1000, protocol order). */
export function familyOfTable(tableId: number): Family | null {
  return FAMILIES[Math.floor(tableId / 1000) - 1] ?? null;
}

export function tableInfo(table: readonly [number, number] | null): TableInfo | null {
  if (!table) return null;
  const [tableId, version] = table;
  const family = familyOfTable(tableId);
  const launch = launchTable(tableId);
  return {
    tableId,
    version,
    family,
    launch,
    name: launch ? launch.name : family ? family.name : `Table ${tableId}`,
    code: launch ? `${launch.code} · table ${tableId}` : family ? `${family.code} · table ${tableId}` : `Table ${tableId}`,
  };
}
