"use client";
// The overview: one scene that changes as the page scrolls, one idea per screen, every figure read from the chain. The live feed keeps
// the first screen and the list of blocks current without a reload.
import Link from "next/link";
import { useEffect, useMemo, useState } from "react";

import { Beat, type SceneStar, Story } from "@swanomaly/ui/stage";

import { type ChainPack, grow, pulse, row, tail, tipOf } from "@/lib/pack";
import { type PeopleInput, scenePeople, sceneModels, type ModelLite } from "@/lib/scene-data";
import { coin, count, endAddress, fixed, type Registry, sceneBlocks, simIn } from "@/lib/view";

import { BlocksTable } from "./BlocksTable";
import { useChain } from "./ChainProvider";
import { RelTime } from "./RelTime";
import { More, Stat } from "./ui";

export interface OverviewProps {
  pack: ChainPack;
  registry: Registry;
  /** Simulations a block can be drawn from today. */
  drawn: number;
  rate: string | null;
  sharesPaid: number;
  wallets: PeopleInput[];
  addresses: number | null;
  newest: string | null;
  circulating: number | null;
  cap: number | null;
  models: ModelLite[];
  exam: { done: number; size: number; number: number } | null;
  research: { stars: number; signals: number; known: number } | null;
  site: string | null;
}

export function OverviewView(p: OverviewProps) {
  const { blocks } = useChain();
  const pack = useMemo(() => grow(p.pack, blocks), [p.pack, blocks]);
  const tip = tipOf(pack);
  const last = row(pack, pack.id.length - 1);
  const sim = simIn(p.registry, last.table_id);
  const beat = pulse(pack, 60);
  const [stars, setStars] = useState<SceneStar[]>([]);
  // The sky is read once the page is quiet: nothing on the first screen needs it.
  useEffect(() => {
    let live = true;
    const t = setTimeout(() => {
      fetch("/research/sky.json")
        .then((r) => (r.ok ? (r.json() as Promise<SceneStar[]>) : []))
        .then((s) => live && setStars(s))
        .catch(() => undefined);
    }, 1200);
    return () => {
      live = false;
      clearTimeout(t);
    };
  }, []);
  const chain = useMemo(() => sceneBlocks(pack, p.registry), [pack, p.registry]);
  const people = useMemo(() => scenePeople(p.wallets), [p.wallets]);
  const models = useMemo(() => sceneModels(p.models), [p.models]);
  const latest = useMemo(() => tail(pack, 10), [pack]);
  const newest = Math.max(0, people.findIndex((x) => x.address === p.newest));
  const lessons = p.models.reduce((s, m) => s + m.lessons, 0);
  return (
    <>
      <Story shapes={["bell", "cube", "chain", "people", "brain", "sky", "bell"]} sim={sim.kind === null ? null : { sim: sim.kind, group: sim.group }} blocks={chain} people={people} newest={newest} models={models} stars={stars}>
        <Beat>
          <h1 className="v-h1">Find the anomaly.</h1>
          <p className="v-lede">Swanomaly is a proof-of-work blockchain. Miners run scientific simulations, every node re-checks the winning run, and each block teaches a small AI.</p>
          <p className="v-tick">
            <span className="v-fig">{count(tip)}</span>
            <span>
              blocks. Latest <RelTime timestamp={last.timestamp} />
              {tip > 0 ? (
                <>
                  , by{" "}
                  <Link className="v-link is-plain v-mono" href={`/address/${last.miner}`}>
                    {endAddress(last.miner)}
                  </Link>
                </>
              ) : null}
            </span>
          </p>
          <div className="v-btns">
            <Link className="v-btn is-primary" href="/mining">
              Start mining
            </Link>
            <Link className="v-btn" href="/blocks">
              Explore the chain
            </Link>
          </div>
        </Beat>
        <Beat right>
          <h2 className="v-h2">There is a simulation inside every block.</h2>
          <p className="v-lede">
            {sim.kind === null ? "Each block carries the winning run of one simulation." : <>Block {count(tip)} was won on <b>{sim.name.toLowerCase()}</b>. {sim.about}</>}
          </p>
          <div className="v-row">
            <Stat value={count(last.share_count)} label="shares paid" />
            <Stat value={fixed(last.difficulty, 2)} label="bits of difficulty" />
            {p.drawn > 0 ? <Stat value={`1 in ${p.drawn}`} label="chance of each simulation" /> : null}
          </div>
          <div className="v-btns">
            <Link className="v-btn" href={`/block/${tip}`}>
              Open block {count(tip)}
            </Link>
            <Link className="v-btn" href="/mining">
              See the simulations
            </Link>
          </div>
        </Beat>
        <Beat>
          <h2 className="v-h2">{pack.from === 0 && chain.length === pack.id.length ? "The whole chain in one object." : "The chain in one object."}</h2>
          <p className="v-lede">Each piece is a block. The longer it is, the more shares it paid. The colour is the field of its simulation. Point at one to read it.</p>
          <div className="v-row">
            {beat.seconds === null ? null : <Stat value={fixed(beat.seconds, 1)} unit="s" label={`between blocks, last ${beat.blocks}`} />}
            {p.rate ? <Stat value={p.rate} label="hashrate estimate" /> : null}
            <Stat value={count(p.sharesPaid)} label={pack.from === 0 ? "shares paid since genesis" : `shares paid, last ${count(pack.id.length)} blocks`} />
          </div>
          <div className="v-btns">
            <Link className="v-btn" href="/blocks">
              Walk through it
            </Link>
          </div>
        </Beat>
        <Beat right>
          <h2 className="v-h2">{p.addresses === null ? "Every address, visible." : `${count(p.addresses)} addresses, all visible.`}</h2>
          <p className="v-lede">Every sphere is an address. Its volume is its balance. Nothing about who holds what is hidden.</p>
          <div className="v-row">
            {p.circulating === null ? null : <Stat value={coin(p.circulating, 0)} label="SWNM circulating" />}
            {p.cap === null ? null : <Stat value={coin(p.cap, 0)} label="SWNM, the hard cap" />}
          </div>
          <div className="v-btns">
            <Link className="v-btn" href="/wallets">
              See every address
            </Link>
          </div>
        </Beat>
        <Beat>
          <h2 className="v-h2">Small models learn from the blocks.</h2>
          <p className="v-lede">These are their real weights, read from the chain. Pale links push an answer up, blue links push it down.</p>
          <div className="v-row">
            {p.models.length ? <Stat value={count(p.models.length)} label="models" /> : null}
            {lessons ? <Stat value={count(lessons)} label="lessons given" /> : null}
            {p.exam ? <Stat value={`${count(p.exam.done)} / ${p.exam.size}`} label={`blocks into exam ${p.exam.number}`} /> : null}
          </div>
          <div className="v-btns">
            <Link className="v-btn" href="/ai">
              Look inside the AI
            </Link>
          </div>
        </Beat>
        <Beat right>
          <h2 className="v-h2">{p.research ? `${count(p.research.stars)} stars searched. No discovery yet.` : "A research programme that shows its failures."}</h2>
          <p className="v-lede">Beside the chain, a research programme reads public space, weather, market and particle data. It publishes what fails as well as what works.</p>
          {p.research ? (
            <div className="v-row">
              <Stat value={count(p.research.signals)} label="signals examined" />
              <Stat value={count(p.research.known)} label="known objects found again" />
              <Stat value="0" label="confirmed discoveries" />
            </div>
          ) : null}
          <div className="v-btns">
            <Link className="v-btn" href="/research">
              Open the research
            </Link>
          </div>
        </Beat>
        <Beat>
          <h2 className="v-h2">Take part.</h2>
          <p className="v-lede">Mine with a processor or an NVIDIA card, hold a wallet on your own device, or run a node and check everything yourself.</p>
          <div className="v-btns">
            {p.site ? (
              <>
                <a className="v-btn is-primary" href={`${p.site}/download`}>
                  Download the miner
                </a>
                <a className="v-btn" href={`${p.site}/wallet`}>
                  Create a wallet
                </a>
                <a className="v-btn" href={`${p.site}/run-a-node`}>
                  Run a node
                </a>
              </>
            ) : (
              <Link className="v-btn is-primary" href="/mining">
                See how mining works
              </Link>
            )}
          </div>
        </Beat>
      </Story>
      <section className="v-sec" aria-labelledby="latest">
        <div className="v-hd">
          <h2 className="v-h2" id="latest">
            Latest blocks
          </h2>
          <More href="/blocks">All {count(tip + 1)} blocks</More>
        </div>
        <BlocksTable pack={latest} registry={p.registry} per={10} caption="Latest blocks, newest first" />
      </section>
    </>
  );
}
