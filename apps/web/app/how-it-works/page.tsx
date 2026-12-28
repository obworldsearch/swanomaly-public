// How it works (§17.2): six screens over one moving scene, one idea each, then the same six steps in full, then "Watch a proof replayed"
// (an interactive piece over recorded blocks) and a short FAQ. Every statement comes from an internal working paper, sections 1 to 5, 7
// and 11, and from the open lottery of block 300 (ADR of 27 December 2026).
import type { Metadata } from "next";
import Link from "next/link";

import { Beat } from "@swanomaly/ui/stage";
import { simOf } from "@swanomaly/ui/stage/sims";

import { ButtonLink, Faq, Page, Section } from "@/components/blocks";
import { ProofReplay } from "@/components/ProofReplay";
import { Tale } from "@/components/Tale";
import { companion, inWords } from "@/lib/site";
import { readStory } from "@/lib/story";

import "./story.css";

export const metadata: Metadata = {
  title: "How it works",
  description: "How a Swanomaly block is made: a simulation is drawn, miners run it, the winning run is public, every node runs it again, and a small AI gets a lesson.",
};
export const dynamic = "force-dynamic";

const FULL: ReadonlyArray<{ title: string; text: readonly string[] }> = [
  {
    title: "The draw",
    text: [
      "For every block, the protocol draws one simulation “table” at random from the active set. They span weather, space weather, space, finance and particle physics.",
      "Every miner in the world works on the same one for that block. The next block draws again.",
    ],
  },
  {
    title: "The search",
    text: [
      "An attempt takes the block template, which already names the miner’s address, and a nonce. It derives a seed from them, runs the simulator from that seed and hashes the result.",
      "The hash decides. Since block 300 every valid run has the same chance, so a machine wins in proportion to the simulations it runs. More mining power raises the difficulty, and blocks keep arriving about every two minutes.",
    ],
  },
  {
    title: "The reveal",
    text: [
      "The winning attempt is public. The block header carries its nonce and its trace digest in the clear, next to the miner and the reward.",
      "Anyone can run the simulator on that nonce and look at the result. Attempts are public by design: a table whose output should not be published is not added.",
    ],
  },
  {
    title: "The replay",
    text: [
      "Every full node runs the winning attempt again, and every paid share too, before it accepts a block. It accepts the block only if the hash passes and the trace digest matches the header. No committee, gateway or vault takes part in deciding that a block is valid.",
      "Attempts that pass an easier test (shares) are paid by the block of their own round: it lists at most 128 of them, and every node replays each one. Half of each share’s value goes to its miner, half to the builder of the block. A reward does not depend only on finding a block.",
    ],
  },
  {
    title: "The lesson",
    text: [
      "Each trained table has a small model whose state is part of the chain’s state. After each block every node applies the same training step, in integer arithmetic, to records the chain itself picks from a real public data file fixed at the genesis. One more model, SPA-10, belongs to no mined table and gets a lesson with every block.",
      "No gradient is sent over the network, and mining does not compute the step. The models are scored on records the training never uses, against a constant guess, in windows of 720 blocks, and both errors are published. Earlier tests of the training on simulator runs measured a very small benefit. We promise no result, and a model score is never a discovery: it decides and confirms nothing.",
    ],
  },
  {
    title: "The study",
    text: [
      "Every winning attempt is public, so anyone can study it. No automated analysis of the attempts runs today; such a tool would stay outside the protocol.",
      "A rare scenario in a simulation is a candidate, however rare. It becomes a discovery only when four things hold: it is physically plausible under the table’s validated model, it is not in the catalogues and the literature we can check, an independent implementation reproduces it, and an expert outside the project confirms it in writing. Only the founder confirms a discovery, with two keys. The protocol and the miners never announce one, and miners get their rewards and no right over any result. None is confirmed today.",
    ],
  },
];

const FAQ: ReadonlyArray<{ q: string; a: string }> = [
  { q: "Can anyone see the simulated events?", a: "Yes. A winning attempt is public: its nonce and trace digest are in the block header, and anyone can run the simulator on them." },
  { q: "Can I check a block myself?", a: "Yes. Run the table’s engine on the block’s nonce and compare the result with the header. A replay costs one simulator run. The explorer has a button that does the hash checks in your browser." },
  { q: "Do I need a pool?", a: "No. A block pays up to 128 shares of its own round. Pools are allowed all the same." },
  { q: "Does mining train an AI?", a: "Your block triggers the lesson, but every full node computes it, not the mining hardware. More miners do not train the models faster." },
  { q: "Is this a forecast of real events?", a: "No. Results are simulation-based insight, not real-world forecasts." },
  { q: "How hard is a block?", a: "Difficulty is shown in bits: k bits means that about 1 attempt in 2^k wins." },
];

export default async function HowItWorks() {
  const d = await readStory();
  const sim = simOf(d.tip?.table_id ?? 1004);
  const n = d.drawn.length;
  return (
    <Page>
      <Tale shapes={["bell", "cube", "chain", "cube", "brain", "sky"]} sim={sim.kind === null ? { sim: 0, group: "earth" } : { sim: sim.kind, group: sim.group }} {...d.scene}>
        <Beat>
          <h1 className="v-h1" id="c0">From a draw to a checked block.</h1>
          <p className="v-lede">
            About every two minutes the chain draws one of {inWords(n)} scientific simulations. Every miner runs that one. Scroll to follow a block from start to finish.
          </p>
          <div className="v-btns">
            <ButtonLink href="#replay">Watch a proof replayed</ButtonLink>
            <ButtonLink href="#in-full" variant="secondary">
              Read it in full
            </ButtonLink>
          </div>
        </Beat>
        <Beat right>
          <h2 className="v-h2" id="c1">
            Miners run it, again and again.
          </h2>
          <p className="v-lede">Each attempt is a full run from a random start, followed by a hash test on its result. Every valid run has the same chance to win.</p>
        </Beat>
        <Beat>
          <h2 className="v-h2" id="c2">
            The winner shows its work.
          </h2>
          <p className="v-lede">The block carries the number that started the winning run, and a digest of the run. Nothing about it is hidden.</p>
        </Beat>
        <Beat right>
          <h2 className="v-h2" id="c3">
            Every node runs it again.
          </h2>
          <p className="v-lede">Same start, same simulation, same result, bit for bit. If it differs, the block is refused. Nobody has to be believed.</p>
          <div className="v-btns">
            <ButtonLink href="#replay">See it happen</ButtonLink>
          </div>
        </Beat>
        <Beat>
          <h2 className="v-h2" id="c4">
            The block teaches a small AI.
          </h2>
          <p className="v-lede">Each simulation has its own model. Every node gives it the same lesson on real public records, and an exam comes every 720 blocks.</p>
          <div className="v-btns">
            <ButtonLink href="/ai" variant="secondary">
              Look at the models
            </ButtonLink>
          </div>
        </Beat>
        <Beat right>
          <h2 className="v-h2" id="c5">
            People decide what it means.
          </h2>
          <p className="v-lede">A rare run is a candidate, never a discovery. That takes four proofs, an outside expert and the founder’s signature. None is confirmed today.</p>
          <div className="v-btns">
            <ButtonLink href={`${companion("explorer")}/research`} variant="secondary" external>
              Open the research
            </ButtonLink>
          </div>
        </Beat>
      </Tale>

      <Section id="replay" title="Watch a proof replayed" lead="Pick a recorded block and follow it from the winning attempt to the verdict. Every figure is that block’s own." wide>
        <ProofReplay />
      </Section>

      <Section id="in-full" title="The six steps in full" lead="The same story, with every rule.">
        <div>
          {FULL.map((c) => (
            <details key={c.title} className="v-fold">
              <summary>
                <span className="v-h3">{c.title}</span>
              </summary>
              <div className="v-fold__body">
                {c.text.map((p) => (
                  <p key={p.slice(0, 24)}>{p}</p>
                ))}
              </div>
            </details>
          ))}
        </div>
      </Section>

      <Section id="questions" title="Short answers">
        <Faq items={FAQ.map(({ q, a }) => ({ q, a: <p>{a}</p> }))} />
        <p>
          More in the <Link href="/faq">FAQ</Link>.
        </p>
        <div className="actions">
          <ButtonLink href="/mine">Start mining</ButtonLink>
          <ButtonLink href={companion("explorer")} variant="secondary" external>
            Open the explorer
          </ButtonLink>
        </div>
      </Section>
    </Page>
  );
}
