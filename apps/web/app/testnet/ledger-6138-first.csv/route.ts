// /testnet/ledger-6138-first.csv: the file byte for byte, so that its SHA-256 is the published one.
import { FIRST_LEDGER_CSV } from "@/lib/testnet-ledger";

export function GET(): Response {
  return new Response(FIRST_LEDGER_CSV, {
    headers: { "content-type": "text/csv; charset=utf-8", "content-disposition": 'attachment; filename="swanomaly-testnet-ledger-6138-first.csv"' },
  });
}
