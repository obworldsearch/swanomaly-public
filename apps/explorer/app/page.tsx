// Overview (§17.2): the chain told in seven screens over one moving scene, then the latest blocks. Every figure is read from the chain or
// from the research service; what does not answer is left out, never replaced by a zero.
import { EmptyState } from "@swanomaly/ui/components";
import { Stage } from "@swanomaly/ui/stage";

import { OverviewView } from "@/components/Overview";
import { LoadError } from "@/components/Phase";
import { windowClock } from "@/lib/ai";
import { api } from "@/lib/api";
import { chainPack } from "@/lib/chain-index";
import { liteModels, readModels } from "@/lib/models";
import { loadNetworkHistory } from "@/lib/net-load";
import { size, tail, tipOf } from "@/lib/pack";
import { pilotStats } from "@/lib/research";
import { SPHERES } from "@/lib/scene-data";
import { websiteUrl } from "@/lib/site";
import { attemptRate, formatRate } from "@/lib/stats";
import { DRAWN, inDraw } from "@/lib/view";
import { readWallets } from "@/lib/wallets";

export const dynamic = "force-dynamic";

export default async function Overview() {
  const client = api();
  // Each read fails on its own: a registry that does not answer must not hide the blocks.
  const [pack, tables, network, history, supply, wallets, ai, pilot] = await Promise.all([
    chainPack(),
    client.tables().catch(() => null),
    client.network().catch(() => null),
    loadNetworkHistory(8),
    client.supply().catch(() => null),
    readWallets().catch(() => null),
    readModels(),
    pilotStats(),
  ]);
  if (!pack || size(pack) === 0) {
    return (
      <Stage scene={{ kind: "bell" }}>
        <h1 className="v-h1">Find the anomaly.</h1>
        <p className="v-lede">Swanomaly is a proof-of-work blockchain. Miners run scientific simulations, every node re-checks the winning run, and each block teaches a small AI.</p>
        <div className="solid v-gap">
          {pack ? (
            <EmptyState title="No block yet" icon="cube" headingLevel={2}>
              New blocks appear here as soon as the chain moves.
            </EmptyState>
          ) : (
            <LoadError title="The chain did not load" headingLevel={2}>
              The explorer could not reach the public API. Reload the page to try again.
            </LoadError>
          )}
        </div>
      </Stage>
    );
  }
  const tip = tipOf(pack);
  const clock = ai ? windowClock(tip, ai.window) : null;
  return (
    <OverviewView
      pack={tail(pack, DRAWN)}
      registry={(tables ?? []).map(({ table_id, code, name }) => ({ table_id, code, name }))}
      drawn={inDraw(tables).length}
      rate={network ? formatRate(attemptRate([...network.series].sort((a, b) => a.height - b.height))) : null}
      sharesPaid={pack.s.reduce((a, b) => a + b, 0)}
      wallets={(wallets?.list ?? []).slice(0, SPHERES).map(({ address, balance, won }) => ({ address, balance, won }))}
      addresses={history?.total ?? network?.addresses_seen ?? null}
      newest={history?.latest[0]?.address ?? null}
      circulating={supply?.circulating_supply ?? null}
      cap={supply?.max_supply ?? null}
      models={ai ? liteModels(ai, tables) : []}
      exam={ai && clock && clock.closed >= ai.firstWindow ? { done: clock.done, size: clock.of, number: clock.closed - ai.firstWindow + 1 } : null}
      research={pilot ? { stars: pilot.stars, signals: pilot.signals, known: pilot.categories.known_object ?? 0 } : null}
      site={websiteUrl()}
    />
  );
}
