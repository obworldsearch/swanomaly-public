// Home (§17.2): a story in nine parts. A hero with the seven launch tables as lights and the chain as a lane of blocks, how a block is made
// (a simulation and a model step), the seven tables, the AI trained by the miners, a block you can check yourself, wallets, mining in minutes,
// what a discovery is, pools, a few questions and a closing call to action. The words come from the pages they point to; nothing here adds a
// claim, a price, a date or a promise. Live figures come from the public API; when it cannot be reached the page says so and plays a labelled
// replay of recorded blocks.
import Link from "next/link";
import { cache, Suspense } from "react";

import type { Ai, Block, Network, Table } from "@swanomaly/sdk";
import { ProofStatus } from "@swanomaly/ui/components";

import { AiPulse, AiWindows, BlockLoop } from "@/components/AiBits";
import { ChainFeed, FeedSeed } from "@/components/ChainFeed";
import { HeroFigures, type HeroFacts } from "@/components/HeroFigures";
import { LinkButton } from "@/components/LinkButton";
import { type SceneTable, SevenScene } from "@/components/SevenScene";
import { TableGallery } from "@/components/TableGallery";
import { api, publicApiBase } from "@/lib/api";
import { type BlockLite, lite } from "@/lib/blocks";
import { RECORDED_TIP, REPLAY_LABEL } from "@/lib/recorded";
import { groupOfTable, type GroupKey } from "@/lib/scene";
import { LAUNCH_TABLES, MAINNET, MAINNET_LIVE, companion, linkingOpen } from "@/lib/site";

import "./home.css";
import "./wow.css";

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
  network: Network | null;
  ai: Ai | null;
}

const LAUNCH_SCENE: SceneTable[] = LAUNCH_TABLES.map((t) => ({ id: t.id, code: t.code, name: t.name }));

const NO_FACTS: Facts = { recent: [], tip: null, tables: LAUNCH_SCENE, registry: false, live: false, network: null, ai: null };

/** One read of the chain per request, shared by every part of the page that needs it. */
const facts = cache(loadFacts);

async function loadFacts(): Promise<Facts> {
  const client = api();
  const [blocks, registry, network, ai] = await Promise.all([
    patient<Block[]>(client.blocks({ limit: 100 }), []),
    patient<Table[] | null>(client.tables(), null),
    patient<Network | null>(client.network(), null),
    patient<Ai | null>(client.ai(), null),
  ]);
  const active = registry?.filter((t) => t.status === "active").map((t) => ({ id: t.table_id, code: t.code, name: t.name })) ?? null;
  const tip = blocks[0];
  return {
    recent: blocks.map(lite),
    tip: tip ? { height: tip.height, tableId: tip.table_id, hash: tip.hash, nonce: tip.nonce, traceDigest: tip.trace_digest, rarityBits: tip.rarity_bits, difficultyBits: tip.difficulty_bits } : null,
    tables: active && active.length > 0 ? active : LAUNCH_SCENE,
    registry: !!active && active.length > 0,
    live: blocks.length > 0,
    network,
    ai,
  };
}

const NETWORK_NAME: Readonly<Record<string, string>> = { mainnet: "Mainnet", testnet: "Public testnet", devnet: "Development network" };

function heroFacts(f: Facts): HeroFacts {
  const name = f.network?.node?.network ?? null;
  return {
    networkName: name ? (NETWORK_NAME[name.toLowerCase()] ?? null) : null,
    addressesSeen: f.network ? f.network.addresses_seen : null,
    firstScored: f.ai ? f.ai.first_scored_height : null,
    windowBlocks: f.ai ? f.ai.window_blocks : null,
  };
}

// ---- Hero ------------------------------------------------------------------------------------------

/*
 * The hero is sent in two layers. The copy is plain markup and goes out with the first bytes, so the first paint already holds the headline and
 * the paragraph (the largest paint). What depends on the chain (the scene's blocks, the figures) is read in parallel and streams in behind: until
 * it arrives the scene shows the seven launch tables and the figures say unknown. Nothing waits for the chain longer than API_PATIENCE_MS.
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
            <p className="hero-tagline">Every block is a simulation, and a lesson for an AI.</p>
            {/* The intro paragraph is the largest paint: it appears at once, so LCP does not wait for an animation (§17.8). */}
            <p className="t-lead">
              Swanomaly miners run scientific simulations of rare events: storms, solar blackouts, superflares, market crashes. Each block also advances small
              AI models on real public data, computed by every full node. Full nodes check both for themselves: no referee decides which block is valid.
            </p>
            <div className="hero-actions enter enter-3">
              <LinkButton href="/mine" variant="primary" magnetic arrow>
                Start mining
              </LinkButton>
              <LinkButton href="/ai" variant="secondary">
                See the AI trained block by block
              </LinkButton>
            </div>
          </div>
          <div className="sc-stage">
            <Suspense fallback={<SevenScene tables={LAUNCH_SCENE} initial={[]} />}>
              <HeroStage />
            </Suspense>
          </div>
        </div>
        <Suspense fallback={<HeroFigures tableCount={LAUNCH_SCENE.length} tablesLabel="Launch tables" initial={null} facts={heroFacts(NO_FACTS)} apiBase={publicApiBase()} />}>
          <HeroNumbers />
        </Suspense>
      </section>
    </ChainFeed>
  );
}

async function HeroFx() {
  const f = await facts();
  return <FeedSeed blocks={f.recent} />;
}

async function HeroStage() {
  const f = await facts();
  const initial = f.live ? f.recent.slice(0, 14).map((b) => ({ height: b.height, tableId: b.table_id })) : [];
  return <SevenScene tables={LAUNCH_SCENE} initial={initial} />;
}

async function HeroNumbers() {
  const f = await facts();
  return <HeroFigures tableCount={f.tables.length} tablesLabel={f.registry ? "Active tables" : "Launch tables"} initial={f.recent} facts={heroFacts(f)} apiBase={publicApiBase()} />;
}

// ---- How a block is made ---------------------------------------------------------------------------

function BlockStory() {
  return (
    <section className="band section" aria-labelledby="how-title" id="how">
      <div className="wrap">
        <header className="section-head reveal">
          <p className="t-eyebrow">How a block is made</p>
          <h2 id="how-title" className="t-headline">
            One block, two jobs
          </h2>
          <p className="t-lead">
            A block is a simulation that was searched and replayed, and a model that was trained. Every full node checks both before it accepts the block.
          </p>
        </header>
        <BlockLoop />
        <p className="section-foot reveal">
          <Link href="/how-it-works" className="text-link">
            The whole story, chapter by chapter
          </Link>
        </p>
      </div>
    </section>
  );
}

// ---- The seven tables --------------------------------------------------------------------------------

async function TablesNow() {
  const f = await facts();
  return (
    <section className="band band-alt section" aria-labelledby="tables-title" id="tables">
      <div className="wrap">
        <header className="section-head reveal">
          <p className="t-eyebrow">The launch tables</p>
          <h2 id="tables-title" className="t-headline">
            Seven simulations, one drawn for every block
          </h2>
          <p className="t-lead">
            Each table is a scientific model of a rare event, with its own engines. Each also carries a small AI that learns from real public records, credited to the people who
            keep them. Equal weight: no table is favoured.
          </p>
        </header>
        <TableGallery ai={f.ai} />
        <p className="section-foot reveal">
          <Link href="/domains" className="text-link">
            Every domain and table of the catalogue
          </Link>
        </p>
      </div>
    </section>
  );
}

// ---- The AI trained block by block --------------------------------------------------------------------

async function AiNow() {
  const f = await facts();
  return (
    <section className="band section ai-band" aria-labelledby="ai-title" id="ai">
      <div className="wrap">
        <header className="section-head reveal">
          <p className="t-eyebrow">The AI trained block by block</p>
          <h2 id="ai-title" className="t-headline">
            An AI that every block teaches, and every node checks
          </h2>
          <p className="t-lead">
            Seven mined tables, eight training tasks. Each block advances the model of its table and one more that no miner works on, in whole numbers that every full node computes; your miner does not. Every {MAINNET.windowBlocks} blocks the models sit an exam on records
            they never trained on, against a constant guess. The result is published whatever it is.
          </p>
        </header>
        <AiPulse ai={f.ai} />
        <div className="split ai-split">
          <ul className="facts-list reveal" role="list">
            <li>Real public data: weather records, space-weather records, exchange rates, planet-candidate catalogues, particle-collision records.</li>
            <li>Honest grading: the score can be above zero, at zero or below, and it is shown either way. A model that does not beat the guess says so.</li>
            <li>A measurement, not a verdict: the score changes no payout and decides no block.</li>
            <li>Never a discovery: a score is not a finding. Only the founder confirms a discovery, on four proofs.</li>
          </ul>
          <div className="reveal">
            <AiWindows />
          </div>
        </div>
        <div className="actions reveal">
          <LinkButton href="/ai" variant="primary" arrow>
            How the AI works
          </LinkButton>
          <LinkButton href={`${companion("explorer")}/ai`} variant="secondary" external>
            See the models live
          </LinkButton>
        </div>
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
    <section className="band section" aria-labelledby="verify-title" id="verify">
      <div className="wrap split">
        <div className="split-copy reveal">
          <p className="t-eyebrow">Verify it yourself</p>
          <h2 id="verify-title" className="t-headline">
            Do not trust it. Run it again.
          </h2>
          <p className="t-lead">
            A block carries the nonce of its winning attempt and its trace digest, in the clear. Run the table&rsquo;s engine on them and compare the result with the header: that is
            exactly what every full node does before it accepts a block. The training step is recomputed the same way, and the block&rsquo;s state commits to the result.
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

// ---- Wallets and addresses -------------------------------------------------------------------------

const APPS = [
  { name: "Web wallet", tag: "Any browser", text: "Keys made and kept in your browser, encrypted with your password. Nothing is sent to us." },
  { name: "Desktop app", tag: "Windows, Linux", text: "Wallet and miner in one app. New versions come from the download page, signed with our published key." },
  { name: "Android app", tag: "Not available yet", text: "A wallet for an Android phone. It cannot be downloaded yet." },
] as const;

function Wallets() {
  return (
    <section className="band band-alt section" aria-labelledby="wallet-title" id="wallets">
      <div className="wrap">
        <header className="section-head reveal">
          <p className="t-eyebrow">Wallets and addresses</p>
          <h2 id="wallet-title" className="t-headline">
            One address, two signatures
          </h2>
          <p className="t-lead">
            A new wallet’s mainnet address is hybrid: it needs a classical signature (Ed25519) and a post-quantum one (ML-DSA-65) together. It starts with{" "}
            <code>{MAINNET.addressPrefix}</code>, and your keys never leave your device.
          </p>
        </header>
        <div className="hy reveal" role="img" aria-label={`A ${MAINNET.addressPrefix} address is made from two keys, ${MAINNET.signatures}, and both signatures are needed to spend.`}>
          <span className="hy-key hy-a">Ed25519</span>
          <span className="hy-plus" aria-hidden="true">
            +
          </span>
          <span className="hy-key hy-b">ML-DSA-65</span>
          <span className="hy-eq" aria-hidden="true">
            =
          </span>
          <span className="hy-addr">
            <code>{MAINNET.addressPrefix}q…</code>
          </span>
        </div>
        <ul className="apps" role="list">
          {APPS.map((a) => (
            <li key={a.name} className="card reveal">
              <p className="t-eyebrow">{a.tag}</p>
              <h3 className="t-title">{a.name}</h3>
              <p>{a.text}</p>
            </li>
          ))}
        </ul>
        <div className="actions reveal">
          <LinkButton href="/wallet" variant="primary" arrow>
            Choose a wallet
          </LinkButton>
          <LinkButton href="/download" variant="secondary">
            Downloads
          </LinkButton>
        </div>
      </div>
    </section>
  );
}

// ---- Mine in minutes -------------------------------------------------------------------------------

const SYSTEMS = [
  {
    name: "Windows",
    status: "Built and tested, not yet published",
    text: "The native Windows miner is built and tested on one machine; it appears on the download page with its checksum and signature when the signed release is published. Until then, a Windows PC can mine through WSL2 with the Linux miner and the same signed packages.",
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
    status: "Not available yet",
    text: "A HiveOS custom-miner archive for Flight Sheets cannot be downloaded yet, and is not yet tested on a real rig.",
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
          <p className="t-lead">A processor is enough to take part. An NVIDIA card is much faster on every launch table, and the seven mainnet launch packages are built with an NVIDIA engine next to the processor one, so mining favours machines with a card.</p>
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
                swanomaly-miner benchmark --table 1003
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

// ---- Discoveries ------------------------------------------------------------------------------------

const PROOFS = [
  ["a", "Plausible", "Physically plausible under the table's validated model."],
  ["b", "Not found", "Not in the catalogues and the literature we can check."],
  ["c", "Reproduced", "Run again by an independent implementation, with the same result."],
  ["d", "Confirmed", "Confirmed in writing by an expert outside the project."],
] as const;

function Discoveries() {
  return (
    <section className="band band-alt section" aria-labelledby="disc-title" id="discoveries">
      <div className="wrap">
        <header className="section-head reveal">
          <p className="t-eyebrow">Discoveries</p>
          <h2 id="disc-title" className="t-headline">
            A discovery needs four proofs and one signature
          </h2>
          <p className="t-lead">
            A rare scenario in a simulation is a candidate, however rare. It becomes a discovery only when all four proofs exist and the founder confirms it. Miners and models never announce one.
          </p>
        </header>
        <ol className="proofs" role="list">
          {PROOFS.map(([k, t, d]) => (
            <li key={k} className="reveal">
              <span className="proofs-k" aria-hidden="true">
                {k}
              </span>
              <h3 className="proofs-t">{t}</h3>
              <p>{d}</p>
            </li>
          ))}
        </ol>
        <div className="empty reveal" role="status">
          <svg viewBox="0 0 48 48" width="40" height="40" aria-hidden="true" focusable="false" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round">
            <circle cx="24" cy="24" r="15" strokeDasharray="3 5" />
            <circle cx="24" cy="24" r="3" />
          </svg>
          <div>
            <p className="empty-t">No discovery is confirmed yet</p>
            <p>No list is shown until the founder confirms one. A candidate is not a discovery, and a model score is never one.</p>
          </div>
        </div>
        <p className="section-foot reveal">
          <Link href="/how-it-works#c5" className="text-link">
            How the study works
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
            Near-winning attempts (shares) are replayed by every node and paid by the block of their round, so a reward does not depend only on finding a block, with or without a pool.
          </p>
        </div>
        <ul className="facts-list reveal" role="list">
          <li>Pools are allowed, and you do not need to ask us.</li>
          <li>A pool hands out block templates paying its own address; the miner accepts only templates that pay exactly the pool address you give it.</li>
          <li>That check protects the work, not the payouts: read how a pool counts shares and what fee it keeps.</li>
          <li>The reference pool is in the source repository and caps its fee at 10 %. The operator and node guides are written and will be published.</li>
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
  ["Do I need a pool?", "No. A block pays up to 128 shares of its own round. Pools are allowed all the same."],
  ["Does mining train an AI?", "Not with mining hardware. Every block advances the small model of its table by one step, and an eighth model that belongs to no mined table, computed by every full node, and more miners do not train them faster. Every 720 blocks each model is graded on held-out records against a constant guess, and the result is published whatever it is. We promise no result from it."],
  ["Can the AI make a discovery?", "No. A model score is a measurement. Only the founder can confirm a discovery, on four proofs, and none is confirmed today."],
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
  const linking = linkingOpen();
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
        <p className="t-lead">
          {MAINNET_LIVE
            ? "Run the miner on the mainnet, or check a block yourself in the explorer."
            : linking
              ? "Link your testnet address, or check a block yourself in the explorer."
              : "Read how mining works, or check a block yourself in the explorer."}
        </p>
        <div className="actions">
          <LinkButton href={linking ? "/testnet#link" : "/mine"} variant="primary" magnetic arrow>
            {MAINNET_LIVE ? "Start mining" : linking ? "How to link" : "How to mine"}
          </LinkButton>
          <LinkButton href={companion("explorer")} variant="secondary" external>
            Open the explorer
          </LinkButton>
        </div>
        <p className="fine">
          For organisations that manage risk: studies, return-period curves, event sets and private compute are planned, not available yet.{" "}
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

export default function Home() {
  return (
    <div className="home">
      <Hero />
      <BlockStory />
      <Suspense fallback={null}>
        <TablesNow />
      </Suspense>
      <Suspense fallback={null}>
        <AiNow />
      </Suspense>
      <Suspense fallback={<Verify facts={NO_FACTS} />}>
        <VerifyNow />
      </Suspense>
      <Wallets />
      <Mine />
      <Discoveries />
      <Pools />
      <Questions />
      <Closing />
    </div>
  );
}
