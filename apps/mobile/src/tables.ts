// The launch tables the mainnet draws (equal weight, one sixth each since ATM-03 left the draw) and the label of any table id. Pure, so the mapping is
// tested: a table id is `1000 * ordinal + number`, the ordinal being the position of its family in the protocol order.
import { FAMILIES } from "@swanomaly/seal";

/** The launch tables in the draw, in the order the project states them. */
export const LAUNCH_TABLES = [1004, 9001, 9004, 8006, 15001, 23012] as const;

/** The public names, ATM-03 (1003) included: it left the draw, its earlier blocks keep their name. */
const TITLES: Readonly<Record<number, string>> = {
  1003: "Extreme rainfall",
  1004: "Tropical cyclone intensity",
  8006: "Superflare",
  8010: "TESS light-curve vetting",
  9001: "Geomagnetic superstorm",
  9004: "Ionospheric blackout",
  15001: "Market crash",
  23012: "Dimuon bump search",
};
/** The name of a table in words; its short label when it has none here. */
export const tableTitle = (id: number): string => TITLES[id] ?? tableName(id);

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

const WORDS = ["zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve"];
/** A small count written out, for a sentence: 6 is "six". */
export const countWord = (n: number) => WORDS[n] ?? String(n);

/** The sentence about the tasks that are trained but never mined, from the models the API reports; `null` when it reports none. */
export function trainingOnlyNote(models: ReadonlyArray<{ code: string; training_only?: boolean }>): string | null {
  const only = models.filter((m) => m.training_only).map((m) => m.code);
  if (only.length === 0) return null;
  return `${only.join(", ")} is training only: it is never mined, and every block of the chain trains its model. That makes ${countWord(LAUNCH_TABLES.length + only.length)} AI training tasks for ${countWord(LAUNCH_TABLES.length)} mined tables.`;
}

