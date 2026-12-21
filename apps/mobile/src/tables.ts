// The seven launch tables of the mainnet (equal weight, one seventh each) and the label of any table id. Pure, so the mapping is
// tested: a table id is `1000 * ordinal + number`, the ordinal being the position of its family in the protocol order.
import { FAMILIES } from "@swanomaly/seal";

/** The mainnet's launch tables, in the order the project states them. */
export const LAUNCH_TABLES = [1003, 1004, 9001, 9004, 8006, 15001, 23012] as const;

export type FamilyKey = "earth" | "water" | "space" | "infra" | "energy" | "economy" | "life" | "science";

/** "ATM-03" for 1003; `null` when the id does not name a family (the mock networks use small ids). */
export function tableLabel(id: number): string | null {
  const ordinal = Math.floor(id / 1000);
  const family = FAMILIES[ordinal - 1];
  if (!family || id < 1000) return null;
  return `${family[0]}-${String(id % 1000).padStart(2, "0")}`;
}

/** The colour family of a table, from the domain group of its family. */
export function tableGroup(id: number): FamilyKey | null {
  const family = FAMILIES[Math.floor(id / 1000) - 1];
  if (!family || id < 1000) return null;
  return family[1] === "infrastructure" ? "infra" : family[1];
}

/** What a block's table is called in a list: its label, or "table N" for an id outside the families. */
export const tableName = (id: number) => tableLabel(id) ?? `table ${id}`;
