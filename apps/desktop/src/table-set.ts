// The tables the person is mining among, for the ribbon and the model chooser: the seven launch tables on the mainnet; on any other network
// (the testnet draws from its own twelve) the tables whose models the API reports, so the app never shows a mainnet list over a testnet.
import type { Family } from "@swanomaly/ui";

import type { AiData } from "./ai-view.ts";
import { LAUNCH_TABLES } from "./launch-tables.ts";
import { tableInfo } from "./table-view.ts";

export interface TableEntry {
  id: number;
  /** "ATM-03" for a launch table, the code the API reports, or "Table 2011". */
  code: string;
  name: string;
  group: Family["group"] | null;
}

export function tableSet(network: string, ai: AiData | null): TableEntry[] {
  if (network === "mainnet") {
    return LAUNCH_TABLES.map((t) => ({ id: t.id, code: t.code, name: t.name, group: tableInfo([t.id, 1])?.family?.group ?? null }));
  }
  const models = ai?.ai.models ?? [];
  return [...models]
    .sort((a, b) => a.table_id - b.table_id)
    .map((m) => {
      const info = tableInfo([m.table_id, 1]);
      return { id: m.table_id, code: m.code || info?.code || `Table ${m.table_id}`, name: info?.name ?? `Table ${m.table_id}`, group: info?.family?.group ?? null };
    });
}
