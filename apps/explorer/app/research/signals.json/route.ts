// Every signal of the star search as compact rows, for the table of the signals page.
import { signalRows } from "@/lib/research";

export const dynamic = "force-dynamic";

export async function GET(): Promise<Response> {
  const all = await signalRows();
  return all ? Response.json(all, { headers: { "cache-control": "public, max-age=1800" } }) : new Response(null, { status: 503 });
}
