// Mining: what a machine does, the simulations in the draw, how a block is won and paid, and who wins.
import type { Metadata } from "next";
import Link from "next/link";

import { SimTile, Stage } from "@swanomaly/ui/stage";
import { simOf } from "@swanomaly/ui/stage/sims";

import { PagedRows } from "@/components/Paged";
import { LoadError } from "@/components/Phase";
import { CoinSplit, Head, Meter, More, Points } from "@/components/ui";
import { drawShare } from "@/lib/ai";
import { api } from "@/lib/api";
import { chainPack } from "@/lib/chain-index";
import { perTable, size, winners } from "@/lib/pack";
import { websiteUrl } from "@/lib/site";
import { count, inDraw, midAddress, plural, share } from "@/lib/view";

export const metadata: Metadata = { title: "Mining", description: "The simulations miners run, how a block is won, and who wins." };
export const dynamic = "force-dynamic";

const WORD = ["No", "One", "Two", "Three", "Four", "Five", "Six", "Seven", "Eight", "Nine", "Ten"];

export default async function MiningPage() {
  const [tables, pack] = await Promise.all([api().tables().catch(() => null), chainPack().catch(() => null)]);
  const site = websiteUrl();
  const live = inDraw(tables).map((t) => ({ t, sim: simOf(t.table_id, t) }));
  const weights = live.map(({ t }) => t.weight + t.sponsored_weight);
  const equal = live.length > 1 && weights.every((w) => w === weights[0]);
  const n = live.length;
  const word = (WORD[n] ?? count(n)).toLowerCase();
  const had = pack ? perTable(pack) : new Map<number, number>();
  const retired = [...had.keys()].filter((id) => tables && !live.some(({ t }) => t.table_id === id)).map((id) => ({ id, sim: simOf(id, tables!.find((t) => t.table_id === id)) }));
  const won = pack ? winners(pack) : [];
  const mined = pack ? size(pack) - (pack.from === 0 ? 1 : 0) : 0;
  const recent = Math.min(500, mined);
  const drawn = live.flatMap(({ sim }) => (sim.kind === null ? [] : [{ sim: sim.kind, group: sim.group, name: sim.name }]));
  return (
    <>
      <Stage scene={drawn.length ? { kind: "tour", sims: drawn } : { kind: "haze" }}>
        <h1 className="v-h1 is-md">Mine by running simulations.</h1>
        <p className="v-lede">
          For every block the chain draws one {n > 1 ? `of ${word} simulations` : "simulation"}. Your machine runs it again and again. A lucky run wins the block, and good runs are paid as shares along the way.
        </p>
        {site ? (
          <div className="v-btns">
            <a className="v-btn is-primary" href={`${site}/download`}>
              Download the miner
            </a>
            <a className="v-btn" href={`${site}/mine`}>
              Setup guides
            </a>
          </div>
        ) : null}
      </Stage>
      <section className="v-sec is-tight">
        <h2 className="sr-only">How to start</h2>
        <Points
          across={3}
          items={[
            ["1. Get the miner", "For Windows and Linux, on a processor or a recent NVIDIA card."],
            ["2. Create a wallet", "It is made on your own device. Keep the recovery phrase for yourself: nobody can give it back to you."],
            ["3. Start", "Paste your address and mine alone or in a pool. Your blocks and shares show up here within seconds."],
          ]}
        />
      </section>
      <section className="v-sec is-clear" data-theme="ink" aria-labelledby="sims">
        <Head
          id="sims"
          title={n > 1 ? `${WORD[n] ?? count(n)} simulations, one drawn per block` : "The simulations"}
          lede={equal ? `Each has the same chance: 1 in ${n}. Open one to see its blocks and what its AI learns.` : "Each is drawn in proportion to its weight. Open one to see its blocks and what its AI learns."}
        >
          <More href="/tables">The full registry</More>
        </Head>
        {tables === null ? (
          <LoadError title="The simulations did not load" headingLevel={3}>
            The explorer could not reach the public API. Reload the page to try again.
          </LoadError>
        ) : (
          <div className="v-tiles">
            {live.map(({ t, sim }, i) => (
              <Link key={t.table_id} className="v-tile" href={`/tables/${t.code}`}>
                {sim.kind === null ? null : <SimTile sim={sim.kind} group={sim.group} />}
                <div className="v-tile__foot">
                  <div>
                    <h3 className="v-h3">{sim.name}</h3>
                    <p className="v-small v-faint">
                      {t.code}
                      {equal ? "" : `, ${share(drawShare(weights[i]!, weights) ?? 0)} of draws`}
                    </p>
                  </div>
                  <div>
                    <span className="v-fig">{pack ? count(had.get(t.table_id) ?? 0) : "–"}</span>
                    <p className="v-small v-faint">blocks</p>
                  </div>
                </div>
              </Link>
            ))}
          </div>
        )}
        <p className="v-small v-faint v-gap-s">
          Animated illustrations.{" "}
          {retired.map(({ id, sim }) => (
            <span key={id}>
              {tables!.some((t) => t.table_id === id) ? <Link className="v-link is-plain" href={`/tables/${sim.code}`}>{sim.name}</Link> : sim.name} was drawn for {plural(had.get(id) ?? 0, "block")} and is no longer mined.{" "}
            </span>
          ))}
        </p>
      </section>
      <section className="v-sec" aria-labelledby="how">
        <Head id="how" title="How a block is won" />
        <Points
          items={[
            ["Draw", `The chain picks one ${n > 1 ? `of the ${word} simulations` : "simulation"}. Everyone works on the same one.`],
            ["Run", "Each attempt is a full run of the simulation from a random start, then a hash test on its result."],
            ["Prove", "The winner publishes its run. Every node replays it bit for bit, and re-checks the shares."],
            ["Teach", "The same block gives a lesson to the small AI model attached to that simulation."],
          ]}
        />
      </section>
      <section className="v-sec" aria-labelledby="who">
        <Head id="who" title="Who gets what" lede="The new coins of each block are divided the same way every time.">
          <More href="/wallets#supply">All the rules of the coin</More>
        </Head>
        <CoinSplit />
      </section>
      <section className="v-sec" aria-labelledby="win">
        <Head id="win" title="Block winners" lede={won.length ? `${plural(won.length, "address")} ${won.length === 1 ? "has" : "have"} won at least one ${pack!.from === 0 ? "block" : `of the last ${count(mined)} blocks`}. One person can own several addresses.` : undefined}>
          <More href="/miners">Winners in detail</More>
        </Head>
        {pack === null ? (
          <LoadError title="The winners did not load" headingLevel={3}>
            The explorer could not reach the public API. Reload the page to try again.
          </LoadError>
        ) : (
          <PagedRows
            caption="Block winners, most blocks first"
            empty="No block won yet."
            heads={[{ head: "Rank" }, { head: "Address" }, { head: "Blocks", num: true }, { head: "Against the first", wide: true }, { head: "All blocks", num: true, wide: true }, { head: `Last ${count(recent)}`, num: true }]}
            rows={won.slice(0, 500).map((w, i) => ({ key: w.address, cells: [<span key="r" className="v-faint">{i + 1}</span>, <Link key="a" className="is-row v-mono" href={`/address/${w.address}`}>{midAddress(w.address)}</Link>, count(w.blocks), <Meter key="m" part={w.blocks / won[0]!.blocks} />, share(w.blocks / mined), share(recent ? w.recent / recent : 0)] }))}
          />
        )}
      </section>
    </>
  );
}
