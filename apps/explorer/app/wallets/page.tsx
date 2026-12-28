// Wallets: every address the chain has shown, as spheres and as a list, how their number grows, and the coin they hold.
import type { Metadata } from "next";
import Link from "next/link";

import { Stage } from "@swanomaly/ui/stage";

import { Draw, type Shape } from "@/components/Draw";
import { Chart } from "@/components/Chart";
import { PagedRows } from "@/components/Paged";
import { LoadError } from "@/components/Phase";
import { CoinSplit, Head, Kv, More, Stat, Strip } from "@/components/ui";
import { WalletTable } from "@/components/WalletTable";
import { api } from "@/lib/api";
import { loadNetworkHistory } from "@/lib/net-load";
import { scenePeople, SPHERES } from "@/lib/scene-data";
import { coin, count, midAddress, plural, share } from "@/lib/view";
import { readWallets } from "@/lib/wallets";

export const metadata: Metadata = { title: "Wallets", description: "Every address the chain has shown, with its balance." };
export const dynamic = "force-dynamic";

/** Rows sent to the browser. */
const LISTED = 2_000;
const ROLE: Record<string, string> = { miner: "Block winner", share_holder: "Share holder", sender: "Sender", recipient: "Recipient" };

export default async function WalletsPage() {
  const [w, history, supply] = await Promise.all([readWallets().catch(() => null), loadNetworkHistory(120), api().supply().catch(() => null)]);
  if (!w) {
    return (
      <Stage scene={{ kind: "haze" }}>
        <h1 className="v-h1 is-md">Every address, visible.</h1>
        <div className="solid v-gap">
          <LoadError title="The addresses did not load" headingLevel={2}>
            The explorer could not reach the public API. Reload the page to try again.
          </LoadError>
        </div>
      </Stage>
    );
  }
  const total = Math.max(w.total, w.list.length);
  const missing = total - w.list.length;
  const latest = history?.latest ?? [];
  const newest = latest[0] ? w.list.findIndex((a) => a.address === latest[0]!.address) : -1;
  const top = Math.min(3, w.list.length);
  const top3 = w.held > 0 ? w.list.slice(0, 3).reduce((s, a) => s + a.balance, 0) / w.held : 0;
  const parts = w.held > 0 ? w.list.filter((a) => a.balance / w.held > 0.002) : [];
  let x = 0;
  return (
    <>
      <Stage
        scene={{ kind: "people", people: scenePeople(w.list, w.held), ...(newest >= 0 && newest < SPHERES ? { newest } : {}) }}
        sceneKey={`people-${w.height}`}
        zoom
        hint={`One person can own several addresses.${newest >= 0 && newest < SPHERES ? ` Orange: the newest one, first seen in block ${count(latest[0]!.height)}.` : ""}${w.list.length > SPHERES ? ` The ${SPHERES} largest are drawn.` : ""}`}
      >
        <h1 className="v-h1">
          {count(total)} {total === 1 ? "address" : "addresses"}.<br />
          All visible.
        </h1>
        <p className="v-lede">Each sphere is one address on the chain. Its volume is its balance. Select one to open it.</p>
      </Stage>
      <section className="v-sec is-tight">
        <Strip label="Addresses at a glance">
          <Stat value={coin(w.held, 0)} label="SWNM held by these addresses" />
          {top > 1 ? <Stat value={share(top3, 0)} label={`held by the ${top === 3 ? "three" : "two"} largest`} /> : null}
          {history?.last_day ? <Stat value={`+${count(history.last_day.new)}`} label="new in the last 24 hours" /> : null}
          {history ? <Stat value={count(history.roles.miners)} label="have won a block" /> : null}
          {history ? <Stat value={count(history.roles.share_holders)} label="have been paid shares" /> : null}
        </Strip>
      </section>
      <section className="v-sec is-tight" aria-labelledby="every">
        <Head id="every" title="Every address" lede="Balances include rewards still maturing: a reward can be spent after 720 blocks." />
        {parts.length ? (
          <Draw
            className="v-parts"
            box="0 0 100 10"
            label={`Part of each address in the total. The largest holds ${share(parts[0]!.balance / w.held)}.`}
            shapes={parts.map((a, i): Shape => {
              const width = (100 * a.balance) / w.held;
              const at = x;
              x += width;
              return ["rect", { x: at.toFixed(3), width: Math.max(0.05, width - 0.18).toFixed(3), height: 10, opacity: Math.max(0.22, 1 - i * 0.09).toFixed(2) }];
            })}
          />
        ) : null}
        {missing > 0 ? <p className="v-small v-dim v-gap-s">{`${plural(missing, "address")} seen on the chain ${missing === 1 ? "is" : "are"} not in this list: this server's API gives the block winners and the newest addresses only.`}</p> : null}
        <div className="v-gap-s">
          <WalletTable held={w.held} rows={w.list.slice(0, LISTED).map((a, i) => ({ address: a.address, balance: a.balance, won: a.won, rank: i + 1 }))} />
        </div>
        {w.list.length > LISTED ? <p className="v-small v-dim v-gap-s">The {count(LISTED)} largest are listed. Search any other address with its full text.</p> : null}
      </section>
      {history ? (
        <section className="v-sec is-tight">
          <div className="v-charts">
            <div>
              <h2 className="v-h3">Addresses seen on the chain</h2>
              <Chart kind="line" fromZero tone={1} points={history.points.map((p) => ({ x: p.height, y: p.total }))} label="Addresses seen on the chain, by block" xName="Block" yName="Addresses" formatX={(h) => `Block ${count(h)}`} formatY={(n) => count(n)} />
              <p className="v-gap-s">
                <More href="/network">Roles and growth in detail</More>
              </p>
            </div>
            <div>
              <h2 className="v-h3">Newest addresses</h2>
              <PagedRows
                caption="Newest addresses"
                heads={[{ head: "Address" }, { head: "First role" }, { head: "Block", num: true }]}
                per={8}
                rows={latest.map((l) => ({ key: l.address, cells: [<Link key="a" className="is-row v-mono" href={`/address/${l.address}`}>{midAddress(l.address)}</Link>, ROLE[l.role] ?? l.role, count(l.height)] }))}
              />
              <p className="v-small v-faint v-gap-s">
                Roles so far: {plural(history.roles.miners, "block winner")}, {plural(history.roles.share_holders, "share holder")}, {plural(history.roles.senders, "sender")}, {plural(history.roles.recipients, "recipient")}. An address can hold several.
              </p>
            </div>
          </div>
        </section>
      ) : null}
      <section className="v-sec" id="supply" aria-labelledby="coin">
        <Head
          id="coin"
          title="The coin"
          lede={supply ? `${coin(supply.max_supply, 0)} SWNM at most, written into the protocol. ${share(supply.created_supply / supply.max_supply, 3)} exists today.` : "20,000,000 SWNM at most, written into the protocol."}
        >
          <More href="/supply">Every figure explained</More>
        </Head>
        <CoinSplit />
        <p className="v-small v-faint v-gap-s">How the new coins of each block are divided. The other half of the fees is burned. This is the rule of the protocol, not a promise of any amount, price or return.</p>
        <div className="v-cols v-gap">
          <div className="v-c6">
            <h3 className="v-h3">Now, in SWNM</h3>
            {supply ? (
              <Kv
                rows={[
                  ["Circulating", coin(supply.circulating_supply)],
                  ["Created so far", coin(supply.created_supply)],
                  ["Mined", coin(supply.mined_supply)],
                  ["Most that mining can create", coin(supply.mining_ceiling)],
                  ["Burned", coin(supply.burned, 8)],
                  ["Share pool", coin(supply.round_pool)],
                ]}
              />
            ) : (
              <p className="v-dim">The supply figures did not load. Reload the page to try again.</p>
            )}
          </div>
          <div className="v-c6">
            <h3 className="v-h3">How new coins appear</h3>
            <Kv
              rows={[
                ["Reward of a block", "10 SWNM at full rate"],
                ["Slow start", "From 75 % to 100 % over the first 21,600 blocks"],
                ["Halving", "Every 1,000,000 blocks"],
                ["Rewards mature", "After 720 blocks, about 24 hours"],
                ["Fees", "Half to the winner, half burned"],
              ]}
            />
          </div>
        </div>
      </section>
    </>
  );
}
