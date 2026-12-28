// The tables the person is mining among, for the ribbon: the mined launch tables on the mainnet; on any other network (the testnet draws
// from its own twelve) the tables whose models the API reports, so the app never shows a mainnet list over a testnet. The model chooser
// adds the training-only tasks the API reports: they have a model but are never drawn.
import type { Family } from "@swanomaly/ui";

import type { AiData } from "./ai-view.ts";
import { LAUNCH_TABLES, RETIRED_TABLES, trainingTask } from "./launch-tables.ts";
import { tableInfo } from "./table-view.ts";

export interface TableEntry {
  id: number;
  /** "ATM-03" for a launch table, the code the API reports, or "Table 2011". */
  code: string;
  name: string;
  group: Family["group"] | null;
  /** No block is mined on it; every block of the chain trains its model. */
  trainingOnly?: boolean;
  /** It left the draw: its model gets no lesson now. */
  retired?: boolean;
}

export function tableSet(network: string, ai: AiData | null): TableEntry[] {
  if (network === "mainnet") {
    return LAUNCH_TABLES.map((t) => ({ id: t.id, code: t.code, name: t.name, group: tableInfo([t.id, 1])?.family?.group ?? null }));
  }
  const models = ai?.ai.models ?? [];
  return [...models]
    .filter((m) => !m.training_only)
    .sort((a, b) => a.table_id - b.table_id)
    .map((m) => entryOf(m));
}

function entryOf(m: { table_id: number; code: string }): TableEntry {
  const info = tableInfo([m.table_id, 1]);
  return { id: m.table_id, code: m.code || info?.code || `Table ${m.table_id}`, name: info?.name ?? `Table ${m.table_id}`, group: info?.family?.group ?? null };
}

/** Every model the chain has: the mined tables, then the training-only tasks and the tables that left the draw, when the API reports them. */
export function modelSet(network: string, ai: AiData | null): TableEntry[] {
  const only = (ai?.ai.models ?? [])
    .filter((m) => m.training_only)
    .sort((a, b) => a.table_id - b.table_id)
    .map((m) => ({ ...entryOf(m), name: trainingTask(m.table_id)?.name ?? entryOf(m).name, trainingOnly: true }));
  const paused =
    network !== "mainnet"
      ? []
      : (ai?.ai.models ?? []).filter((m) => RETIRED_TABLES.some((t) => t.id === m.table_id)).map((m) => ({ ...entryOf(m), retired: true }));
  return [...tableSet(network, ai), ...only, ...paused];
}
