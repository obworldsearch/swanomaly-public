// Home (§17.2): a story in eight parts. A hero with the chain as light (a canvas scene over a still image
// the server draws), how a block is made, a block you can check yourself, mining in minutes, the eight
// science families, pools, a few questions, and a closing call to action. The words come from the pages
// they point to; nothing here adds a claim, a price or a promise. Live figures come from the public API;
// when it cannot be reached the page says so and plays a labelled replay of recorded blocks.
import Link from "next/link";
import { cache, Suspense } from "react";

import type { Block, Table } from "@swanomaly/sdk";
import { FAMILIES, GROUP_NAMES } from "@swanomaly/ui";
import { ProofStatus } from "@swanomaly/ui/components";

import { ChainFeed, FeedSeed } from "@/components/ChainFeed";
import { AttemptsDiagram, ReplayDiagram, RewardDiagram } from "@/components/Diagrams";
import { HeroFigures } from "@/components/HeroFigures";
import { HeroStill } from "@/components/HeroStill";
import { LinkButton } from "@/components/LinkButton";
import { SceneLayer } from "@/components/SceneLayer";
import { api, publicApiBase } from "@/lib/api";
import { type BlockLite, lite } from "@/lib/blocks";
import { RECORDED_BLOCKS, RECORDED_TIP, REPLAY_LABEL, replayTimeline } from "@/lib/recorded";
import { GROUP_ORDER, GROUP_SHORT, groupOfTable, tablesByGroup, type GroupKey } from "@/lib/scene";
import { LAUNCH_TABLES, companion } from "@/lib/site";

import "./home.css";

export const dynamic = "force-dynamic";

/** The page does not wait for a slow chain: after this long it treats the API as unreachable, and the browser keeps trying. */
const API_PATIENCE_MS = 1_200;

function patient<T>(p: Promise<T>, fallback: T): Promise<T> {
  return Promise.race([p.catch(() => fallback), new Promise<T>((resolve) => setTimeout(() => resolve(fallback), API_PATIENCE_MS))]);
}

const mid = (v: string, head = 8, tail = 6) => (v.length > head + tail + 1 ? `${v.slice(0, head)}…${v.slice(-tail)}` : v);

interface Facts {
  recent: BlockLite[];
  tip: { height: number; tableId: number; hash: string; nonce: string; traceDigest: string; rarityBits: string; difficultyBits: string } | null;
  tables: Array<{ id: number; code: string; name: string }>;
  /** True when the tables come from the registry, false when they are the launch list. */
  registry: boolean;
  live: boolean;
}

const NO_FACTS: Facts = {
  recent: [],
  tip: null,
  tables: LAUNCH_TABLES.map((t) => ({ id: t.id, code: t.code, name: t.name })),
  registry: false,
  live: false,
};

/** One read of the chain per request, shared by every part of the page that needs it. */
const facts = cache(loadFacts);

async function loadFacts(): Promise<Facts> {
  const client = api();
  const [blocks, registry] = await Promise.all([patient<Block[]>(client.blocks({ limit: 100 }), []), patient<Table[] | null>(client.tables(), null)]);
  const active = registry?.filter((t) => t.status === "active").map((t) => ({ id: t.table_id, code: t.code, name: t.name })) ?? null;
  const tip = blocks[0];
  return {
    recent: blocks.map(lite),
    tip: tip ? { height: tip.height, tableId: tip.table_id, hash: tip.hash, nonce: tip.nonce, traceDigest: tip.trace_digest, rarityBits: tip.rarity_bits, difficultyBits: tip.difficulty_bits } : null,
    tables: active && active.length > 0 ? active : LAUNCH_TABLES.map((t) => ({ id: t.id, code: t.code, name: t.name })),
    registry: !!active && active.length > 0,
    live: blocks.length > 0,
  };
}

// ---- Hero ------------------------------------------------------------------------------------------

/*
 * The hero is sent in two layers. The copy is plain markup and goes out with the first bytes, so the first paint already holds
 * the headline and the paragraph (the largest paint). What depends on the chain (the scene layer, the still image with its blocks,
 * the figures) is read in parallel and streams in behind: until it arrives the stage shows the launch tables and the figures say
 * unknown. Nothing waits for the chain longer than API_PATIENCE_MS.
 */
function Hero() {
  return (
    <ChainFeed apiBase={publicApiBase()}>
      <section className="hero grain vignette" data-scene="pending" aria-labelledby="hero-title">
        <Suspense fallback={null}>
          <HeroFx />
        </Suspense>
        <div className="hero-inner">
          <div className="hero-copy">
            <p className="t-eyebrow enter">Proof of Black Swan</p>
            <h1 id="hero-title" className="t-display">
              Find the anomaly<span className="dot">.</span>
            </h1>
            <p className="hero-tagline">Mining that explores rare scenarios</p>
            {/* The intro paragraph is the largest paint: it appears at once, so LCP does not wait for an animation (§17.8). */}
            <p className="t-lead">
              Swanomaly miners explore rare simulated scenarios: record heatwaves, grid blackouts, rogue waves, market crashes. Each attempt is one run of a
              scientific model, and anyone can run it again to check it.
            </p>
            <div className="hero-actions enter enter-3">
              <LinkButton href="/mine" variant="primary" magnetic arrow>
                Start mining
              </LinkButton>
              <LinkButton href="/how-it-works" variant="secondary">
                See how it works
              </LinkButton>
            </div>
          </div>
          <Suspense fallback={<HeroStill tables={tablesByGroup(NO_FACTS.tables)} chain={[]} recorded={false} />}>
            <HeroStage />
          </Suspense>
        </div>
        <Suspense fallback={<HeroFigures tableCount={NO_FACTS.tables.length} tablesLabel="Launch tables" initial={null} />}>
          <HeroNumbers />
        </Suspense>
      </section>
    </ChainFeed>
  );
}

async function HeroFx() {
  const f = await facts();
  return (
    <>
      <FeedSeed blocks={f.recent} />
      <SceneLayer tables={f.tables} />
    </>
  );
}

async function HeroStage() {
  const f = await facts();
  const chain = f.live
    ? f.recent.slice(0, 14).map((b) => ({ height: b.height, tableId: b.table_id }))
    : replayTimeline(RECORDED_BLOCKS)
        .slice(0, 6)
        .map((s) => ({ height: s.height, tableId: s.tableId }))
        .reverse();
  return <HeroStill tables={tablesByGroup(f.tables)} chain={chain} recorded={!f.live} />;
}

async function HeroNumbers() {
  const f = await facts();
  return <HeroFigures tableCount={f.tables.length} tablesLabel={f.registry ? "Active tables" : "Launch tables"} initial={f.recent} />;
}

// ---- How a block is made ---------------------------------------------------------------------------

const STEPS = [
  {
    n: "01",
    title: "A simulation attempt",
    text: "Each block, the protocol draws one simulation table. Miners run it on a nonce, and an attempt wins when its simulated event is rarer than the current difficulty and a small hash condition passes.",
    diagram: <AttemptsDiagram />,
  },
  {
    n: "02",
    title: "A public replay",
    text: "The winning attempt is public: every node runs it again, and every paid share too, and accepts the block only if the results match.",
    diagram: <ReplayDiagram />,
  },
  {
    n: "03",
    title: "A shared reward",
    text: "Every subsidy is split: 90 % to miners and 10 % to the Development Fund.",
    diagram: <RewardDiagram />,
    more: { href: "/mine#earn", label: "How the miners' share is split" },
  },
] as const;

function HowItWorks() {
  return (
    <section className="band section" aria-labelledby="how-title" id="how">
      <div className="wrap">
        <header className="section-head reveal">
          <p className="t-eyebrow">How a block is made</p>
          <h2 id="how-title" className="t-headline">
            A simulation, a public replay, a shared reward
          </h2>
          <p className="t-lead">Every full node checks each block by running the winning attempt again.</p>
        </header>
        <ol className="steps-grid" role="list">
          {STEPS.map((s) => (
            <li key={s.n} className="step reveal">
              <div className="step-art">{s.diagram}</div>
              <p className="step-n" aria-hidden="true">
                {s.n}
              </p>
              <h3 className="t-title">{s.title}</h3>
              <p>{s.text}</p>
              {"more" in s ? (
                <Link href={s.more.href} className="text-link">
                  {s.more.label}
                </Link>
              ) : null}
            </li>
          ))}
        </ol>
      </div>
    </section>
  );
}

// ---- Verify it yourself ----------------------------------------------------------------------------

function Verify({ facts }: { facts: Facts }) {
  const live = facts.tip;
  const rec = RECORDED_TIP;
  const b = live ?? rec;
  const group: GroupKey | null = groupOfTable(b.tableId);
  const table = facts.tables.find((t) => t.id === b.tableId);
  const rows: Array<[string, string, string?]> = [
    ["Block", b.height.toLocaleString("en-US")],
    ["Table", table ? `${table.code} · ${table.name}` : `Table ${b.tableId}`],
    ["Block hash", mid(b.hash), b.hash],
    ["Nonce of the winning attempt", mid(b.nonce), b.nonce],
    ["Trace digest", mid(b.traceDigest), b.traceDigest],
    ["Rarity", `${b.rarityBits} bits (about 1 in 2^${b.rarityBits} attempts)`],
  ];
  return (
    <section className="band band-alt section" aria-labelledby="verify-title" id="verify">
      <div className="wrap split">
        <div className="split-copy reveal">
          <p className="t-eyebrow">Verify it yourself</p>
          <h2 id="verify-title" className="t-headline">
            Do not trust it. Run it again.
          </h2>
          <p className="t-lead">
            A block carries the nonce of its winning attempt and its trace digest, in the clear. Run the table&rsquo;s engine on them and compare the result
            with the header: that is exactly what every full node does before it accepts a block.
          </p>
          <div className="actions">
            <LinkButton href={companion("explorer")} variant="primary" external arrow>
              Open the explorer
            </LinkButton>
            <LinkButton href="/how-it-works#c3" variant="secondary">
              How the replay works
            </LinkButton>
          </div>
        </div>
        <figure className="proof reveal" aria-labelledby="proof-title">
          <figcaption id="proof-title" className="proof-head">
            <span className={`proof-title fam fam-${group ?? "none"}`}>
              <span className="proof-swatch" aria-hidden="true" />
              {live ? "Latest block" : REPLAY_LABEL}
            </span>
            <ProofStatus status={live ? "replayed" : "stale"} label={live ? "Replayed by full nodes" : "Recorded, not live"} size="sm" />
          </figcaption>
          <dl className="proof-rows">
            {rows.map(([k, v, full]) => (
              <div key={k}>
                <dt>{k}</dt>
                <dd>
                  <code title={full}>
                    <span aria-hidden={full ? true : undefined}>{v}</span>
                    {full ? <span className="sr-only">{full}</span> : null}
                  </code>
                </dd>
              </div>
            ))}
          </dl>
          {live ? null : (
            <p className="proof-note">The live chain cannot be reached from here, so this is a block recorded on a development network. The explorer shows the live chain.</p>
          )}
        </figure>
      </div>
    </section>
  );
}

// ---- Mine in minutes -------------------------------------------------------------------------------

const SYSTEMS = [
  {
    name: "Windows",
    status: "Native miner in test",
    text: "The native Windows miner is not on the download page yet. Until it is published, a Windows PC can mine through WSL2 with the Linux miner and the same signed packages.",
    href: "/mine#windows",
    label: "Windows guide",
  },
  {
    name: "Linux",
    status: "Download, check, run",
    text: "Get the miner from the download page, check its SHA-256 and signature, make it executable, run the self-test, then start. An NVIDIA card adds the --gpu option.",
    href: "/mine#linux",
    label: "Linux guide",
  },
  {
    name: "HiveOS",
    status: "Custom-miner archive",
    text: "The miner comes as a HiveOS custom-miner archive for Flight Sheets. The HiveOS package is in test and appears on the download page once a signed release is published.",
    href: "/mine#hiveos",
    label: "HiveOS guide",
  },
] as const;

function Mine() {
  return (
    <section className="band section" aria-labelledby="mine-title" id="mine">
      <div className="wrap">
        <header className="section-head reveal">
          <p className="t-eyebrow">Mine in minutes</p>
          <h2 id="mine-title" className="t-headline">
            Mine with the machine you have
          </h2>
          <p className="t-lead">A processor is enough to take part. An NVIDIA card makes most tables much faster.</p>
        </header>
        <ul className="systems" role="list">
          {SYSTEMS.map((s) => (
            <li key={s.name} className="card reveal">
              <p className="t-eyebrow">{s.status}</p>
              <h3 className="t-title">{s.name}</h3>
              <p>{s.text}</p>
              <Link href={s.href} className="text-link">
                {s.label}
              </Link>
            </li>
          ))}
        </ul>
        <div className="terminal-row reveal">
          <figure className="terminal">
            <figcaption>Check the engines, then measure your machine</figcaption>
            <pre tabIndex={0}>
              <code>
                <span className="prompt" aria-hidden="true">
                  ${" "}
                </span>
                swanomaly-miner self-test{"\n"}
                <span className="prompt" aria-hidden="true">
                  ${" "}
                </span>
                swanomaly-miner benchmark --table 1011
              </code>
            </pre>
          </figure>
          <div className="actions">
            <LinkButton href="/download" variant="primary" arrow>
              Download
            </LinkButton>
            <LinkButton href="/mine" variant="secondary">
              Read the mining guide
            </LinkButton>
          </div>
        </div>
        <p className="fine reveal">Every file has a SHA-256 checksum and a signature: check them before you run anything.</p>
      </div>
    </section>
  );
}

// ---- Science families ------------------------------------------------------------------------------

function Families({ facts }: { facts: Facts }) {
  const by = tablesByGroup(facts.tables);
  const activeFamilies = new Set(facts.tables.map((t) => FAMILIES[Math.floor(t.id / 1000) - 1]?.code).filter(Boolean));
  return (
    <section className="band band-alt section" aria-labelledby="fam-title" id="families">
      <div className="wrap">
        <header className="section-head reveal">
          <p className="t-eyebrow">The registry</p>
          <h2 id="fam-title" className="t-headline">
            Eight science families, {FAMILIES.length} domains
          </h2>
          <p className="t-lead">
            {activeFamilies.size} of the {FAMILIES.length} domains have active tables {facts.registry ? "at the moment" : "at launch"}. The others are prepared and switched on later.
          </p>
        </header>
        <ul className="families" role="list">
          {GROUP_ORDER.map((g) => {
            const list = by[g] ?? [];
            const domains = FAMILIES.filter((f) => f.group === g);
            return (
              <li key={g} className={`card family fam fam-${g} reveal`}>
                <p className="family-name">
                  <span className="family-swatch" aria-hidden="true" />
                  <span>
                    <span className="sr-only">Family: </span>
                    {GROUP_SHORT[g]}
                  </span>
                </p>
                <h3 className="family-title">{GROUP_NAMES[g]}</h3>
                <p className="family-tables">
                  {list.length > 0 ? (
                    <>
                      <strong>
                        {list.length} active {list.length === 1 ? "table" : "tables"}
                      </strong>
                      <span>{list.map((t) => t.code).join(" · ")}</span>
                    </>
                  ) : (
                    <>
                      <strong>Prepared</strong>
                      <span>Not active yet</span>
                    </>
                  )}
                </p>
                <p className="family-domains">
                  {domains.map((d) => (
                    <Link key={d.code} href={`/domains/${d.code.toLowerCase()}`} title={d.name}>
                      {d.code}
                    </Link>
                  ))}
                </p>
              </li>
            );
          })}
        </ul>
        <p className="section-foot reveal">
          <Link href="/domains" className="text-link">
            See every domain and table
          </Link>
        </p>
      </div>
    </section>
  );
}

// ---- Pools -----------------------------------------------------------------------------------------

function Pools() {
  return (
    <section className="band section" aria-labelledby="pools-title" id="pools">
      <div className="wrap split split-narrow">
        <div className="split-copy reveal">
          <p className="t-eyebrow">Pools</p>
          <h2 id="pools-title" className="t-headline">
            With a pool or without
          </h2>
          <p className="t-lead">
            Near-winning attempts (shares) are replayed by every node and paid in the next block, so small miners are paid steadily, with or without a pool.
          </p>
        </div>
        <ul className="facts-list reveal" role="list">
          <li>Pools are allowed, and you do not need to ask us.</li>
          <li>A pool hands out block templates paying its own address; the miner accepts only templates that pay exactly the pool address you give it.</li>
          <li>That check protects the work, not the payouts: read how a pool counts shares and what fee it keeps.</li>
          <li>The reference pool, which is being written together with an operator guide, caps its fee at 10 %.</li>
          <li>
            <Link href="/mine#pools" className="text-link">
              Mining in a pool
            </Link>
          </li>
        </ul>
      </div>
    </section>
  );
}

// ---- Questions -------------------------------------------------------------------------------------

const QUESTIONS: ReadonlyArray<readonly [string, string]> = [
  ["Is this a forecast of real events?", "No. Results are simulation-based insight, not real-world forecasts."],
  ["Can I check a block myself?", "Yes. Run the table's engine on the block's nonce and compare the result with the header. A replay costs one simulator run."],
  ["Do I need a pool?", "No. Shares are paid in the next block, up to 128 per block. Pools are allowed all the same."],
  ["Does mining train an AI?", "Yes, it is part of the protocol; its accuracy is published against a baseline from block 720 on. We promise no result from it."],
];

function Questions() {
  return (
    <section className="band band-alt section" aria-labelledby="faq-title" id="questions">
      <div className="wrap split split-narrow">
        <div className="split-copy reveal">
          <p className="t-eyebrow">Questions</p>
          <h2 id="faq-title" className="t-headline">
            The short answers
          </h2>
          <p className="t-lead">The rest is in the FAQ.</p>
          <div className="actions">
            <LinkButton href="/faq" variant="secondary">
              Read the FAQ
            </LinkButton>
          </div>
        </div>
        <div className="faq-list reveal">
          {QUESTIONS.map(([q, a]) => (
            <details key={q}>
              <summary>{q}</summary>
              <p>{a}</p>
            </details>
          ))}
        </div>
      </div>
    </section>
  );
}

// ---- Closing call to action -------------------------------------------------------------------------

function Closing() {
  return (
    <section className="closing grain vignette" aria-label="Get started">
      <div className="wrap closing-inner">
        <svg className="chain-rule" viewBox="0 0 360 24" aria-hidden="true" focusable="false">
          <line x1="0" y1="12" x2="318" y2="12" />
          {[24, 72, 120, 168, 216, 264].map((x) => (
            <rect key={x} x={x - 4} y="8" width="8" height="8" rx="2" />
          ))}
          <rect className="is-head" x="300" y="6" width="12" height="12" rx="2.5" />
          <circle cx="340" cy="12" r="8" />
        </svg>
        <h2 id="closing-title" className="t-display">
          Find the anomaly<span className="dot">.</span>
        </h2>
        <p className="t-lead">Mine the public testnet, or check a block yourself.</p>
        <div className="actions">
          <LinkButton href="/mine" variant="primary" magnetic arrow>
            Start mining
          </LinkButton>
          <LinkButton href={companion("explorer")} variant="secondary" external>
            Open the explorer
          </LinkButton>
        </div>
        <p className="fine">
          For organisations that manage risk: studies, return-period curves, event sets and private compute.{" "}
          <Link href="/enterprise" className="text-link">
            Swanomaly Enterprise
          </Link>
        </p>
      </div>
    </section>
  );
}

async function VerifyNow() {
  return <Verify facts={await facts()} />;
}

async function FamiliesNow() {
  return <Families facts={await facts()} />;
}

export default function Home() {
  return (
    <div className="home">
      <Hero />
      <HowItWorks />
      <Suspense fallback={<Verify facts={NO_FACTS} />}>
        <VerifyNow />
      </Suspense>
      <Mine />
      <Suspense fallback={<Families facts={NO_FACTS} />}>
        <FamiliesNow />
      </Suspense>
      <Pools />
      <Questions />
      <Closing />
    </div>
  );
}
