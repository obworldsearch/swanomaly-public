// Overview (§17.2): the live chain headline, the distinct addresses seen on chain, the stream of blocks, the activity of every
// table, the supply and the constellation. The frame of the page is sent at once and the data streams in behind a skeleton of the
// same size.
import { Suspense } from "react";

import { Dashboard } from "@/components/Dashboard";
import { DashboardSkeleton } from "@/components/Skeletons";
import { api, publicApiBase } from "@/lib/api";
import { lite } from "@/lib/chain";
import { loadNetworkHistory } from "@/lib/net-load";
import { networkOfAddress, networkOfPrefix } from "@/lib/net-name";

import "./net.css";

export const dynamic = "force-dynamic";

async function OverviewData() {
  const client = api();
  // Each read fails on its own: a registry that does not answer must not hide the blocks.
  const [blocks, tables, network, history, supply] = await Promise.all([
    client.blocks({ limit: 100 }).then((b) => b.map(lite)).catch(() => null),
    client.tables().catch(() => null),
    client.network().catch(() => null),
    loadNetworkHistory(),
    client.supply().catch(() => null),
  ]);
  const name = (network?.node ? networkOfPrefix(network.node.network) : null) ?? networkOfAddress(blocks?.[0]?.miner);
  return (
    <Dashboard
      initial={blocks}
      tables={tables ? tables.map(({ table_id, code, name, family, status, weight }) => ({ table_id, code, name, family, status, weight })) : null}
      history={history}
      wallets={network ? network.addresses_seen : null}
      supply={supply}
      network={name}
      apiBase={publicApiBase()}
    />
  );
}

export default function Overview() {
  return (
    <Suspense fallback={<DashboardSkeleton />}>
      <OverviewData />
    </Suspense>
  );
}
