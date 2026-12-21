// The signed ledger exactly as the founder wrote it, so anyone can check the signatures without trusting this server. Only a file that
// passes the same check as the page is served; otherwise the address does not exist.
import { readLedger } from "@/lib/disc";

export const dynamic = "force-dynamic";

export function GET(): Response {
  const v = readLedger();
  if (!v) return new Response("Not found", { status: 404 });
  return new Response(v.raw, { headers: { "content-type": "application/json; charset=utf-8", "cache-control": "no-store", "x-content-type-options": "nosniff" } });
}
