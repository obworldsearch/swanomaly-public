// /testnet/ledger-6138.csv: the file byte for byte, so that its SHA-256 is the published one.
import { LEDGER_CSV } from "@/lib/testnet-ledger";

export function GET(): Response {
  return new Response(LEDGER_CSV, {
    headers: { "content-type": "text/csv; charset=utf-8", "content-disposition": 'attachment; filename="swanomaly-testnet-ledger-6138.csv"' },
  });
}
