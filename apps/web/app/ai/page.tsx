// The AI trained by the miners (ADR 0142, 0146, 0149, 0166): every block trains the small model of its table, every node recomputes the step, and
// every 720 blocks each model is graded on records it never trained on, against a constant guess. A measurement only. The page explains it in
// plain words, shows the live state of the eight models with honest empty states, lists the real-data tasks with their reserves and credits,
// and says what this AI is not. Every figure comes from the public API or is a fixed rule of the chain.
import type { Metadata } from "next";
import Link from "next/link";

import { AiPulse, AiWindows, BlockLoop, ModelBoard } from "@/components/AiBits";
import { ButtonLink, Callout, Card, Cards, Faq, Page, PageHero, Section } from "@/components/blocks";
import { api } from "@/lib/api";
import { groupOfTable } from "@/lib/scene";
import { DATA_CREDITS, LAUNCH_TABLES, MAINNET, TRAINING_ONLY_TASKS, companion } from "@/lib/site";

import "../wow.css";

export const metadata: Metadata = {
  title: "The AI trained block by block",
  description: "Every block trains a small AI model on real public data, computed by every full node, and every 720 blocks the models are graded on records they never trained on.",
};
export const dynamic = "force-dynamic";

const FAQ = [
  {
    q: "Does the AI change who is paid, or which blocks are accepted?",
    a: <p>No. The score is a measurement. It changes nothing that is accepted or paid. The training step itself is part of every block, but it decides nothing about the block&rsquo;s reward.</p>,
  },
  {
    q: "Do more miners train the AI faster?",
    a: <p>No. There is one training step per block and one block about every two minutes, whatever the number of miners. Full nodes compute the step; the mining work computes none of it. A miner can also run a full node on the same computer, which then computes that same step once per block. More miners make the chain harder to attack and the recorded simulated events rarer, up to a limit set for each table.</p>,
  },
  {
    q: "Can a model score below zero?",
    a: <p>Yes. A skill at zero or below means the model did no better than the constant guess. It is published all the same, and it is a fair result: a small model on real data often learns little.</p>,
  },
  {
    q: "Is this AI predicting real events?",
    a: <p>No. It learns a modest pattern in a public file of past records and is graded on records held back from it. It is not a forecast, and we promise no result from it.</p>,
  },
  {
    q: "Does the AI find discoveries?",
    a: <p>No. A model score is never a discovery. A discovery needs four proofs and the founder&rsquo;s confirmation, and none is confirmed today.</p>,
  },
  {
    q: "Where can I see the scores?",
    a: (
      <p>
        On this page for the eight training tasks, and in the <a href={`${companion("explorer")}/ai`}>explorer</a> with the figures of every window. Until the first window closes, no score exists, and the
        pages say so.
      </p>
    ),
  },
];

export default async function AiPage() {
  const ai = await api()
    .ai()
    .catch(() => null);
  const W = MAINNET.windowBlocks.toLocaleString("en-US");
  return (
    <Page>
      <PageHero
        eyebrow="The AI trained block by block"
        title="Every block teaches a small AI. Every node checks the lesson."
        lead={`Mining here is a search. Each block also advances two small AI models by one step on real public data: the model of its table, and one that no miner works on. Every full node computes those steps while it checks the block; the mining work does not, and more miners do not train a model faster. Every ${W} blocks the models are graded on records they never trained on.`}
        seed={21}
      >
        <ButtonLink href="#board" arrow>
          See the eight models
        </ButtonLink>
        <ButtonLink href="#grading" variant="secondary">
          How it is graded
        </ButtonLink>
      </PageHero>

      <Section id="loop" eyebrow="One block, two jobs" title="What happens when a block is made" lead="The simulation proves the work. The model steps are a second job, done by the full nodes. They share one block, one hash and one state.">
        <BlockLoop />
        <p>
          A node that computes another model than the block says refuses the block, exactly as it refuses a block whose replay does not match. Nobody has to be trusted to say the AI was trained.
        </p>
      </Section>

      <Section id="live" eyebrow="Right now" title="Where the chain stands" lead="Read from the public API each time this page loads. Unknown is written as unknown.">
        <AiPulse ai={ai} />
      </Section>

      <Section id="board" eyebrow="The eight models" title="Seven mined tables, eight small lessons" lead="Each mined table trains its own model on its own real public data. An eighth model, SPA-10, is trained with every block and is never mined. A model that has not been graded shows no score: the empty track is on purpose.">
        <ModelBoard ai={ai} />
        <h3>What each model is asked</h3>
        <Cards>
          {[...LAUNCH_TABLES, ...TRAINING_ONLY_TASKS].map((t) => (
            <Card key={t.code} title={`${t.code} · ${t.name}`} tag={t.source} family={groupOfTable(t.id) ?? undefined}>
              <p>Learns {t.learns}.</p>
              <p className="text-14">{t.credit}</p>
            </Card>
          ))}
        </Cards>
      </Section>

      <Section id="grading" eyebrow="The exam" title={`Graded every ${W} blocks, on records the model never saw`}>
        <div className="split">
          <div className="pg-body">
            <p>
              Each model has a file of real records, fixed when the network starts and pinned by its hash in the genesis. The file is split once: the training part is used by the
              training steps, and the held-out part is never drawn by any step.
            </p>
            <p>
              During a window, the chain scores the model on held-out records and, side by side, scores a constant guess: always the same answer, the base rate of the training part. When the {W} blocks
              are over, the window closes and both errors are published. The <strong>skill</strong> is one minus the model&rsquo;s error over the guess&rsquo;s error: above zero, the model beat the guess.
            </p>
            <p>
              Scoring starts at block {W}, so before the first window closes there is no score to show. That is not a failure: it is how the chain is built.
            </p>
          </div>
          <AiWindows />
        </div>
      </Section>

      <Section id="recompute" eyebrow="Nothing to take on trust" title="Every node recomputes it">
        <Cards>
          <Card title="Whole numbers">
            <p>The training step uses integer arithmetic only, so every processor gets the same result, bit for bit. Two nodes that disagree would split the chain, so this is checked against golden vectors on Windows and Linux.</p>
          </Card>
          <Card title="Nothing travels but the block">
            <p>No gradient and no model is sent between nodes. Each node picks the examples from the chain itself, takes the step, and compares the result with what the block commits to.</p>
          </Card>
          <Card title="The data is pinned">
            <p>The hash of each data file is written into the chain&rsquo;s state at the genesis. A node holding another file refuses to run, so nobody can quietly swap the lessons.</p>
          </Card>
        </Cards>
      </Section>

      <Section id="reserves" eyebrow="Honest limits" title="What each task does and does not say">
        <ul>
          <li>
            Small models on real public data learn <strong>modest</strong> patterns. A score is a measurement of that pattern on held-out records, never a forecast and never a discovery.
          </li>
          <li>
            The <strong>Kepler</strong> task (SWX-04) predicts what the archive decided for stars held out at random. It is not a prospective test and says nothing about future decisions. The <strong>TESS</strong> task
            (SPA-06) predicts the archive&rsquo;s disposition for candidates found after those it trained on. Neither finds a planet or claims one, and neither is the physics of its table.
          </li>
          <li>
            The <strong>light-curve</strong> task (SPA-10) sorts a signal already found in a TESS light curve. It searches nothing and confirms nothing. Its score on held-out records is best after 11 to 22 days of blocks in our measurements and then falls slowly,
            and its file is fixed when the network starts.
          </li>
          <li>The labels of the vetting tasks come partly from software and from statistical validation that uses the same kinds of properties as the inputs. That circularity cannot be removed.</li>
          <li>The <strong>PHY-12</strong> task is a modest correlation in CMS open data of 2012. It is not a physics result.</li>
          <li>A reading is valid only at the table that hosts the task. The same task on another table would draw other records and could score differently, so no reading carries over.</li>
          <li>Earlier tests of this training on simulator runs measured a very small benefit. We promise no result.</li>
        </ul>
        <Callout tone="note" title="What this AI is not">
          <p>It is not an oracle, a forecast or a discovery engine, and it never decides or confirms anything. It is a small model whose training and grading anyone can recompute.</p>
        </Callout>
      </Section>

      <Section id="credits" eyebrow="Credits" title="The data the models learn from">
        <ul>
          {DATA_CREDITS.map((c) => (
            <li key={c}>{c}</li>
          ))}
        </ul>
        <p className="text-14">
          The tables themselves, and what each simulates, are on the <Link href="/domains">domains page</Link>. How a block is made is in <Link href="/how-it-works">how it works</Link>.
        </p>
      </Section>

      <Section id="questions" eyebrow="Questions" title="About the AI">
        <Faq items={FAQ} />
      </Section>
    </Page>
  );
}
