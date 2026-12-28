// Home (§17.2): the project told in seven screens over one moving scene, then the simulations, a real block to check, how to take part and
// the questions. The words come from the pages they point to; nothing here adds a claim, a price or a promise. Live figures come from the
// public API; what does not answer is left out, never replaced by a zero.
import Link from "next/link";

import { Beat, SimTile } from "@swanomaly/ui/stage";
import { simOf } from "@swanomaly/ui/stage/sims";

import { ButtonLink, CoinSplit, Faq } from "@/components/blocks";
import { Tale } from "@/components/Tale";
import { MAINNET, companion, inWords } from "@/lib/site";
import { readStory, type StoryData } from "@/lib/story";

export const dynamic = "force-dynamic";

const n = (x: number) => x.toLocaleString("en-US");
const mid = (v: string, head = 10, tail = 8) => (v.length > head + tail + 1 ? `${v.slice(0, head)}…${v.slice(-tail)}` : v);
const cap = (w: string) => w[0]!.toUpperCase() + w.slice(1);

const Stat = ({ value, label }: { value: string; label: string }) => (
  <div className="v-stat">
    <span className="v-fig">{value}</span>
    <span>{label}</span>
  </div>
);

function Opening({ d }: { d: StoryData }) {
  const explorer = companion("explorer");
  const sim = simOf(d.tip?.table_id ?? 1004);
  const shown = sim.kind === null ? simOf(1004) : sim;
  return (
    <Tale shapes={["bell", "cube", "chain", "brain", "people", "sky", "bell"]} sim={{ sim: shown.kind ?? 0, group: shown.group }} {...d.scene}>
      <Beat>
        <h1 className="v-h1">Find the anomaly.</h1>
        <p className="v-lede">
          Swanomaly is a proof-of-work blockchain. Its miners run scientific simulations of rare events: storms, superflares, market crashes. Every node runs the winning one again, and each block teaches a
          small AI.
        </p>
        {d.tip ? (
          <p className="v-tick">
            <span className="v-fig">{n(d.tip.height)}</span>
            <span>blocks on the mainnet</span>
          </p>
        ) : null}
        <div className="v-btns">
          <ButtonLink href="/mine">Start mining</ButtonLink>
          <ButtonLink href="/how-it-works" variant="secondary">
            See how it works
          </ButtonLink>
        </div>
      </Beat>
      <Beat right>
        <h2 className="v-h2">Mining that computes something.</h2>
        <p className="v-lede">
          For each block the chain draws one of {inWords(d.drawn.length)} simulations.{" "}
          {d.tip && sim.kind !== null ? (
            <>
              Block {n(d.tip.height)} was won on <b>{sim.name.toLowerCase()}</b>.{" "}
            </>
          ) : null}
          {shown.about}
        </p>
        <div className="v-row">
          <Stat value={`1 in ${d.drawn.length}`} label="chance of each simulation" />
          <Stat value="2 min" label="between blocks, the target" />
        </div>
        <div className="v-btns">
          <ButtonLink href="/domains" variant="secondary">
            See the simulations
          </ButtonLink>
        </div>
      </Beat>
      <Beat>
        <h2 className="v-h2">Do not trust it. Run it again.</h2>
        <p className="v-lede">Each piece here is a real block. It carries everything needed to repeat its winning run, and every full node does exactly that before it accepts it. No referee decides.</p>
        <div className="v-btns">
          <ButtonLink href={`${explorer}/blocks`} external>
            Explore the chain
          </ButtonLink>
          <ButtonLink href="/how-it-works#replay" variant="secondary">
            Watch a replay
          </ButtonLink>
        </div>
      </Beat>
      <Beat right>
        <h2 className="v-h2">Every block is a lesson.</h2>
        <p className="v-lede">
          Each simulation has a small AI that learns from real public records: hurricanes, solar storms, exchange rates, stars, particles. You are looking at their real weights, read from the chain.
        </p>
        <div className="v-row">
          {d.scene.models.length ? <Stat value={n(d.scene.models.length)} label="models" /> : null}
          {d.lessons === null ? null : <Stat value={n(d.lessons)} label="lessons given" />}
          {d.exam ? <Stat value={`${n(d.exam.done)} / ${n(d.exam.window)}`} label="blocks into the exam" /> : null}
        </div>
        <div className="v-btns">
          <ButtonLink href="/ai" variant="secondary">
            Look inside the AI
          </ButtonLink>
        </div>
      </Beat>
      <Beat>
        <h2 className="v-h2">Your keys stay with you.</h2>
        <p className="v-lede">
          Each sphere is an address on the chain. A wallet is made on your own device, and an address needs two signatures to spend: one classical, one built to resist quantum computers.
        </p>
        {d.addresses ? (
          <div className="v-row">
            <Stat value={n(d.addresses)} label="addresses seen" />
          </div>
        ) : null}
        <div className="v-btns">
          <ButtonLink href="/wallet" variant="secondary">
            Create a wallet
          </ButtonLink>
        </div>
      </Beat>
      <Beat right>
        <h2 className="v-h2">{d.stars ? `${n(d.stars)} stars searched. No discovery yet.` : "Research that shows its failures."}</h2>
        <p className="v-lede">Beside the chain, a research programme reads public space, weather, market and particle data. It publishes what fails as well as what works, and claims nothing it cannot prove.</p>
        <div className="v-btns">
          <ButtonLink href={`${explorer}/research`} variant="secondary" external>
            Open the research
          </ButtonLink>
        </div>
      </Beat>
      <Beat>
        <h2 className="v-h2">Take part.</h2>
        <p className="v-lede">Mine with a processor or a recent NVIDIA card, on Windows or Linux. Or run a node, and check everything yourself.</p>
        <div className="v-btns">
          <ButtonLink href="/download">Download</ButtonLink>
          <ButtonLink href="/mine" variant="secondary">
            Mining guide
          </ButtonLink>
          <ButtonLink href="/run-a-node" variant="secondary">
            Run a node
          </ButtonLink>
        </div>
      </Beat>
    </Tale>
  );
}

function Simulations({ d }: { d: StoryData }) {
  return (
    <section className="v-sec is-clear" data-theme="ink" aria-labelledby="sims">
      <div className="v-hd">
        <div>
          <h2 className="v-h2" id="sims">
            {cap(inWords(d.drawn.length))} simulations
          </h2>
          <p className="v-lede">One is drawn for every block, all with the same base weight. Open one to see its blocks.</p>
        </div>
        <Link className="v-link" href="/domains">
          What each one computes <span aria-hidden="true">→</span>
        </Link>
      </div>
      <div className="v-tiles">
        {d.drawn.map((t) => {
          const s = simOf(t.id, t);
          return (
            <a key={t.id} className="v-tile" href={`${companion("explorer")}/tables/${t.code}`}>
              {s.kind === null ? null : <SimTile sim={s.kind} group={s.group} />}
              <div className="v-tile__foot">
                <div>
                  <h3 className="v-h3">{s.name}</h3>
                  <p className="v-small v-faint">{t.code}</p>
                </div>
              </div>
            </a>
          );
        })}
      </div>
      <p className="v-small v-faint v-gap-s">Animated illustrations.</p>
    </section>
  );
}

function Proof({ d }: { d: StoryData }) {
  const b = d.tip;
  if (!b) return null;
  const sim = simOf(b.table_id, d.tables?.find((t) => t.table_id === b.table_id) ?? null);
  const rows: ReadonlyArray<readonly [string, string, string?]> = [
    ["Block", n(b.height)],
    ["Simulation", sim.name],
    ["Nonce of the winning run", mid(b.nonce), b.nonce],
    ["Digest of the run", mid(b.trace_digest), b.trace_digest],
    ["Block hash", mid(b.hash), b.hash],
    ["Difficulty", `${Number(b.difficulty_bits).toFixed(2)} bits`],
  ];
  return (
    <section className="v-sec" aria-labelledby="proof">
      <div className="v-cols">
        <div className="v-c5">
          <h2 className="v-h2" id="proof">
            The latest block, and what proves it
          </h2>
          <p className="v-lede v-gap-s">Start the simulation from this nonce and you must get this digest. That is the check every full node makes, and you can make it too.</p>
          <div className="v-btns">
            <ButtonLink href={`${companion("explorer")}/block/${b.height}`} external>
              Check block {n(b.height)}
            </ButtonLink>
          </div>
        </div>
        <dl className="v-kv v-c7">
          {rows.flatMap(([k, v, full]) => [
            <dt key={k}>{k}</dt>,
            <dd key={`${k}-v`} className={full ? "v-mono" : undefined} title={full}>
              <span aria-hidden={full ? true : undefined}>{v}</span>
              {full ? <span className="sr-only">{full}</span> : null}
            </dd>,
          ])}
        </dl>
      </div>
    </section>
  );
}

const SYSTEMS: ReadonlyArray<readonly [string, string, string]> = [
  ["Windows", "The desktop app is a wallet and a miner in one window. A command-line miner is there too.", "/mine#windows"],
  ["Linux", "One program: check it, run its self-test, start it. Add --gpu for an NVIDIA card.", "/mine#linux"],
  ["HiveOS", "A custom-miner archive for Flight Sheets. It is not yet tested on a real rig.", "/mine#hiveos"],
];

const Part = () => (
  <section className="v-sec" aria-labelledby="part">
    <div className="v-hd">
      <div>
        <h2 className="v-h2" id="part">
          Mine with the machine you have
        </h2>
        <p className="v-lede">A processor is enough to take part. A recent NVIDIA card is much faster. Every file is signed, and you can check it before you run it.</p>
      </div>
      <Link className="v-link" href="/download">
        All downloads <span aria-hidden="true">→</span>
      </Link>
    </div>
    <div className="v-cols">
      {SYSTEMS.map(([name, text, href]) => (
        <div key={name} className="v-c4">
          <h3 className="v-h3">{name}</h3>
          <p className="v-dim">{text}</p>
          <p className="v-gap-s">
            <Link className="v-link" href={href}>
              {name} guide <span aria-hidden="true">→</span>
            </Link>
          </p>
        </div>
      ))}
    </div>
    <h3 className="v-h3 v-gap w-split-t">Where the coins of a block go</h3>
    <CoinSplit />
    <p className="v-dim v-gap-s">
      At most 20,000,000 SWNM can ever exist, and all of it is mined or earned. <Link className="v-link is-plain" href="/token">The rules of the coin</Link>.
    </p>
  </section>
);

const STEPS: ReadonlyArray<readonly [when: string, title: string, text: string]> = [
  ["December 2026", "Foundation", "Testnet completed, mainnet launched, source code published. Done."],
  ["January to February", "Ecosystem", "A faster network, new pools, better tools, a larger community, and a first exchange listing as a priority."],
  ["March to April", "Scientific intelligence", "Measurable results from the on-chain AI, a wider Discovery Engine, new research tables validated."],
  ["May to June", "Sponsored science", "Organizations fund research campaigns in SWNM, and the miners who run them earn more."],
];

const Next = () => (
  <section className="v-sec" aria-labelledby="next">
    <div className="v-hd">
      <div>
        <h2 className="v-h2" id="next">
          Where it goes from here
        </h2>
        <p className="v-lede">A network secured by miners. Research funded by organizations. An ecosystem powered by SWNM.</p>
      </div>
      <Link className="v-link" href="/roadmap">
        The roadmap <span aria-hidden="true">→</span>
      </Link>
    </div>
    <ol className="road" role="list">
      {STEPS.map(([when, title, text], i) => (
        <li key={title} data-done={i === 0 ? "" : undefined}>
          <p className="v-small v-faint">{when}</p>
          <h3 className="v-h3">{title}</h3>
          <p className="v-dim">{text}</p>
        </li>
      ))}
    </ol>
    <p className="v-small v-faint v-gap-s">Targets for 2027, not promises.</p>
  </section>
);

const PROOFS: ReadonlyArray<readonly [string, string]> = [
  ["Plausible", "It makes physical sense under the validated model of its simulation."],
  ["New", "It is not in the catalogues and the literature we can check."],
  ["Reproduced", "An independent implementation gives the same result."],
  ["Confirmed", "An expert outside the project confirms it in writing."],
];

const Discoveries = () => (
  <section className="v-sec" aria-labelledby="disc">
    <div className="v-hd">
      <div>
        <h2 className="v-h2" id="disc">
          What it takes to call it a discovery
        </h2>
        <p className="v-lede">Four proofs, then the founder&rsquo;s signature. Miners and models never announce one. None is confirmed today.</p>
      </div>
      <a className="v-link" href={`${companion("explorer")}/discoveries`}>
        The ledger <span aria-hidden="true">→</span>
      </a>
    </div>
    <div className="v-gates is-four">
      {PROOFS.map(([t, text]) => (
        <div key={t} className="v-gate">
          <h3 className="v-h3">{t}</h3>
          {text}
        </div>
      ))}
    </div>
  </section>
);

const QUESTIONS: ReadonlyArray<readonly [string, string]> = [
  ["Is this a forecast of real events?", "No. Results are simulation-based insight, not real-world forecasts."],
  ["Do I need a pool?", "No. A block pays up to 128 shares of its own round, so a reward does not depend only on finding a block. Pools are allowed, and you do not need to ask us: read how a pool counts shares and what fee it keeps."],
  ["Does my hardware train the AI?", `No. Your block triggers one lesson, and every full node computes it. More miners do not train the models faster. Every ${MAINNET.windowBlocks} blocks each model is graded against a constant guess, and the result is published whatever it is.`],
  ["Can the AI make a discovery?", "No. A model score is a measurement. Only the founder can confirm a discovery, on four proofs."],
  ["Is there anything for companies?", "Our goal is that organizations fund research campaigns in SWNM, with a first pilot by the end of June 2027, subject to technical validation and to partners. The roadmap and the Enterprise page say more."],
];

export default async function Home() {
  const d = await readStory();
  return (
    <>
      <Opening d={d} />
      <Simulations d={d} />
      <Proof d={d} />
      <Part />
      <Next />
      <Discoveries />
      <section className="v-sec pg-s" aria-labelledby="questions">
        <header className="pg-head">
          <h2 className="v-h2" id="questions">
            Short answers
          </h2>
          <p className="v-lede">
            The rest is in the{" "}
            <Link className="v-link is-plain" href="/faq">
              FAQ
            </Link>
            .
          </p>
        </header>
        <div className="pg-body">
          <Faq items={QUESTIONS.map(([q, a]) => ({ q, a: <p>{a}</p> }))} />
        </div>
      </section>
    </>
  );
}
