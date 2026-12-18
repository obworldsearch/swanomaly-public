// The table being mined, with the colour and the label of its science family (design tokens: `family-*`, always with text).
import { FAMILIES, type Family } from "@swanomaly/ui";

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
  /** "Hydrology and water", or "Table 2011" when the family is not known. */
  name: string;
  /** The family code and the table id: "HYD-11 · table 3011". */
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
  return {
    tableId,
    version,
    family,
    name: family ? family.name : `Table ${tableId}`,
    code: family ? `${family.code} · table ${tableId}` : `Table ${tableId}`,
  };
}
