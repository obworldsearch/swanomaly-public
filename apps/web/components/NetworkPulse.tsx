// The network's vital signs, read from the public API on the server at each request. When the API does not
// answer, the block says so plainly and shows nothing invented.
import { utc } from "@swanomaly/ui";
import type { Block, Network, Status, Table } from "@swanomaly/sdk";

import { api } from "@/lib/api";
import { NETWORK } from "@/lib/site";
import { Callout, Facts, Figures } from "@/components/blocks";

export interface Pulse {
  reachable: boolean;
  status: Status | null;
  network: Network | null;
  tip: Block | null;
  tables: Table[] | null;
}

export async function readPulse(): Promise<Pulse> {
  const client = api();
  const [status, network, blocks, tables] = await Promise.all([
    client.status().catch(() => null),
    client.network().catch(() => null),
    client.blocks({ limit: 1 }).catch(() => []),
    client.tables().catch(() => null),
  ]);
  return { reachable: status !== null, status, network, tip: blocks[0] ?? null, tables };
}

const seconds = (ms: number) => `${(ms / 1000).toFixed(0)} s`;

export function PulseFacts({ pulse, now }: { pulse: Pulse; now: number }) {
  if (!pulse.reachable) {
    return (
      <Callout tone="info" title="No live figure from here">
        <p>
          The public API does not answer from here right now, so no live figure is shown. The network may be restarting; try again in a minute, or open
          the explorer.
        </p>
      </Callout>
    );
  }
  const n = pulse.network;
  const age = pulse.tip ? Math.max(0, now - pulse.tip.timestamp) : null;
  const active = pulse.tables?.filter((t) => t.status === "active").length ?? null;
  const figures: Array<readonly [string, string, string?]> = [
    ["Chain height", pulse.status ? pulse.status.height.toLocaleString("en-US") : "Unknown"],
    ["Active tables", active === null ? "Unknown" : String(active)],
  ];
  if (n) figures.push(["Difficulty", Number(n.difficulty_bits).toFixed(1), "bits"]);
  const rows: Array<readonly [string, string]> = [
    ["Latest block", pulse.tip ? `${utc(pulse.tip.timestamp)}${age !== null ? ` (${age < 90 ? `${Math.round(age)} s` : `${Math.round(age / 60)} min`} ago)` : ""}` : "No block yet"],
  ];
  if (n) {
    if (n.window_blocks > 1) rows.push(["Mean block time", `${seconds(n.mean_block_time_ms)} over the last ${n.window_blocks} blocks (target ${NETWORK.targetBlockSeconds} s)`]);
    if (n.node) rows.push(["Node peers", String(n.node.peers)]);
  }
  return (
    <>
      <Figures items={figures} />
      <Facts items={rows} />
    </>
  );
}
