// Overview (§17.2): the live chain headline, the stream of blocks, the activity of every table and the constellation. The
// frame of the page is sent at once and the data streams in behind a skeleton of the same size.
import { Suspense } from "react";

import { Dashboard } from "@/components/Dashboard";
import { DashboardSkeleton } from "@/components/Skeletons";
import { api } from "@/lib/api";
import { lite } from "@/lib/chain";

export const dynamic = "force-dynamic";

async function OverviewData() {
  const client = api();
  // Each read fails on its own: a registry that does not answer must not hide the blocks.
  const [blocks, tables, wallets] = await Promise.all([
    client.blocks({ limit: 100 }).then((b) => b.map(lite)).catch(() => null),
    client.tables().catch(() => null),
    client.network().then((n) => n.addresses_seen).catch(() => null),
  ]);
  return <Dashboard initial={blocks} tables={tables ? tables.map(({ table_id, code, name, family, status }) => ({ table_id, code, name, family, status })) : null} wallets={wallets} />;
}

export default function Overview() {
  return (
    <Suspense fallback={<DashboardSkeleton />}>
      <OverviewData />
    </Suspense>
  );
}
