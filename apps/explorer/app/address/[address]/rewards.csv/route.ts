// /address/<address>/rewards.csv: every mining reward of the address, one line each, for a spreadsheet or a tax return.
import { ApiError } from "@swanomaly/sdk";
import { earningRows, earningsCsv } from "@swanomaly/ui";

import { api } from "@/lib/api";
import { allRewards, complete } from "@/lib/rewards-csv";

export const dynamic = "force-dynamic";

const say = (status: number, text: string) => new Response(`${text}\n`, { status, headers: { "content-type": "text/plain; charset=utf-8", "cache-control": "no-store" } });

export async function GET(_: Request, { params }: { params: Promise<{ address: string }> }): Promise<Response> {
  const { address } = await params;
  if (!/^[a-z0-9]{8,100}$/.test(address)) return say(400, "This is not an address.");
  const client = api();
  try {
    const { rewards, cut } = await allRewards((page) => client.rewards(address, page));
    if (!complete(rewards)) return say(503, "The export is not available at the moment. Try again later.");
    return new Response(earningsCsv(earningRows(rewards), address), {
      headers: {
        "content-type": "text/csv; charset=utf-8",
        "content-disposition": `attachment; filename="swanomaly-rewards-${address.slice(0, 12)}${cut ? "-latest" : ""}.csv"`,
        "cache-control": "no-store",
      },
    });
  } catch (e) {
    if (e instanceof ApiError && (e.status === 400 || e.status === 404)) return say(e.status, "This is not an address of this network.");
    return say(503, "The rewards did not load. Try again in a moment.");
  }
}
