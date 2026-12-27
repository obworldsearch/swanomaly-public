// What the launch banner of an open page asks: has the mainnet started working, can an address still be linked.
import { mainnetState } from "../../lib/mainnet.ts";

export const dynamic = "force-dynamic";

export async function GET(): Promise<Response> {
  return Response.json(await mainnetState(), { headers: { "cache-control": "no-store" } });
}
