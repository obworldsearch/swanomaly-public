// What the discovery pages read: the founder's signed ledger (a file named by the deployment, checked against the founder keys it
// names) and the counts the founder may publish. Nothing else: the explorer has no database of discoveries, and no route of the public
// API lists them.
import { loadLedgerFromEnv, type VerifiedLedger } from "@swanomaly/ui/discovery/verify";

import { api } from "@/lib/api";

/** The verified ledger, or null: no file, a file that is not the founder's, or one that fails any rule. */
export const readLedger = (): VerifiedLedger | null => loadLedgerFromEnv(process.env);

/** The published counts, or null when the founder has not published them or the API did not answer. */
export async function readCounts(): Promise<{ candidates: number; confirmed: number } | null> {
  const c = await api()
    .contribution()
    .catch(() => null);
  return c?.published ? { candidates: c.candidates, confirmed: c.confirmed } : null;
}
