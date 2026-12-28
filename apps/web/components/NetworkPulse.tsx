// The network's vital signs, read from the public API on the server at each request. When the API does not
// answer, the block says so plainly and shows nothing invented.
import { ago, utc } from "@swanomaly/ui";
import { NO_DATA } from "@swanomaly/ui/phase";
import type { Block, Network, Status, Table } from "@swanomaly/sdk";

import { api } from "@/lib/api";
import { inDraw } from "@/lib/chain";
import { mainnetState } from "@/lib/mainnet";
import { NETWORK } from "@/lib/site";
import { Callout, Facts, Figures } from "@/components/blocks";

export interface Pulse {
  reachable: boolean;
  /** The mainnet is not at work yet: no figure is expected. */
  waiting: boolean;
  status: Status | null;
  network: Network | null;
  tip: Block | null;
  tables: Table[] | null;
}

export async function readPulse(): Promise<Pulse> {
  const client = api();
  const [mainnet, status, network, blocks, tables] = await Promise.all([
    mainnetState(),
    client.status().catch(() => null),
    client.network().catch(() => null),
    client.blocks({ limit: 1 }).catch(() => []),
    client.tables().catch(() => null),
  ]);
  return { reachable: status !== null, waiting: !mainnet.live, status, network, tip: blocks[0] ?? null, tables };
}

const seconds = (ms: number) => `${(ms / 1000).toFixed(0)} s`;

export function PulseFacts({ pulse, now }: { pulse: Pulse; now: number }) {
  if (!pulse.reachable && pulse.waiting) {
    return (
      <Callout tone="info" title={NO_DATA.title}>
        <p>{NO_DATA.body}</p>
      </Callout>
    );
  }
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
  const active = pulse.tables ? inDraw(pulse.tables).length : null;
  const figures: Array<readonly [string, string, string?]> = [
    ["Chain height", pulse.status ? pulse.status.height.toLocaleString("en-US") : "Unknown"],
    ["Simulations in the draw", active === null ? "Unknown" : String(active)],
  ];
  if (n) figures.push(["Difficulty", Number(n.difficulty_bits).toFixed(1), "bits"]);
  const rows: Array<readonly [string, string]> = [
    ["Latest block", pulse.tip ? `${utc(pulse.tip.timestamp)} (${ago(pulse.tip.timestamp, now)})` : "No block yet"],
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
