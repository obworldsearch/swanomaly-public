// The AI (ADR 0142, 0146, 0149, 0166): every block trains the small model of its table, every node recomputes the step, and
// every 720 blocks each model is graded on records it never trained on, against a constant guess. A measurement only. The page explains it in
// plain words, shows the models with their real weights and honest empty states, lists the real-data tasks with their reserves and credits,
// and says what this AI is not. Every figure comes from the public API or is a fixed rule of the chain.
import type { Metadata } from "next";
import Link from "next/link";

import { AiPulse, AiWindows, ModelBoard } from "@/components/AiBits";
import { ButtonLink, Callout, Faq, Page, PageHero, Section, Steps } from "@/components/blocks";
import { api } from "@/lib/api";
import { readModels, readTables, sceneModels } from "@/lib/chain";
import { DATA_CREDITS, MAINNET, MINED_TABLES, TRAINING_ONLY_TASKS, companion } from "@/lib/site";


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
    a: <p>No. There is one training step per block and one block about every two minutes, whatever the number of miners. Full nodes compute the step; the mining work computes none of it. A miner can also run a full node on the same computer, which then computes that same step once per block. More miners make the chain harder to attack.</p>,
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
        On this page, and in the <a href={`${companion("explorer")}/ai`}>explorer</a> with the figures of every window. Until the first window closes, no score exists, and the
        pages say so.
      </p>
    ),
  },
];

export default async function AiPage() {
  const [ai, models, tables] = await Promise.all([
    api()
      .ai()
      .catch(() => null),
    readModels(),
    readTables(),
  ]);
  const scene = models?.list.length ? sceneModels(models, tables) : [];
  const W = MAINNET.windowBlocks.toLocaleString("en-US");
  return (
    <Page>
      <PageHero
        title="Every block teaches a small AI."
        lead={`Each block gives one lesson to a small model, on real public data, and every full node computes it again to check it. Every ${W} blocks the models sit an exam on records they never saw.`}
        scene={scene.length && models ? { kind: "brain", models: scene, done: (models.height % models.window) + 1, window: models.window } : { kind: "bell" }}
        sceneKey={`brain-${models?.height ?? 0}`}
        hint={scene.length ? "Their real weights, read from the chain. Pale links push an answer up, blue links push it down. The ring is the exam under way." : undefined}
      >
        <ButtonLink href="#board">
          See the models
        </ButtonLink>
        <ButtonLink href="#grading" variant="secondary">
          How it is graded
        </ButtonLink>
      </PageHero>

      <Section id="live" title="Where they stand" lead="Read from the chain each time this page loads. A figure that cannot be read is written as unknown." wide>
        <AiPulse ai={ai} />
        <ModelBoard ai={ai} />
        <p>
          <a href={`${companion("explorer")}/ai`} className="v-link">
            Follow them in the explorer <span aria-hidden="true">→</span>
          </a>
        </p>
      </Section>

      <Section id="loop" title="One block, one lesson" lead="The simulation proves the work. The lesson is a second job, done by the full nodes, not by the mining hardware.">
        <Steps
          items={[
            ["A simulation is drawn", <p key="1">Every miner works on the same one. A lucky run wins the block.</p>],
            ["Its model gets a lesson", <p key="2">The chain picks 32 real records from the model&rsquo;s public file. 24 are studied, 8 are only used to grade. One more model, SPA-10, gets a lesson with every block.</p>],
            ["Every node does it again", <p key="3">In whole numbers, so the result is the same on every machine. A node that finds another model than the block says refuses the block.</p>],
            [`After ${W} blocks, an exam`, <p key="4">The model is compared with a constant guess, always the same answer. The result is published whatever it is.</p>],
          ]}
        />
      </Section>

      <Section id="board" title="What each model is asked" lead="One question per model, on public records kept by others and credited to them." wide>
        <ul className="sims" role="list">
          {[...MINED_TABLES, ...TRAINING_ONLY_TASKS].map((t) => (
            <li key={t.code}>
              <div>
                <h3 className="v-h3">{t.name}</h3>
                <p className="v-small v-faint">
                  {t.code}
                  {TRAINING_ONLY_TASKS.some((x) => x.code === t.code) ? ", never mined" : ""}
                </p>
              </div>
              <p>Learns {t.learns}.</p>
              <p className="v-small v-faint">{t.credit}</p>
            </li>
          ))}
        </ul>
        <p>
          The model of extreme rainfall (ATM-03) is paused: its simulation left the draw, so it gets no lesson now.
        </p>
      </Section>

      <Section id="grading" title="How the exam works" wide>
        <AiWindows />
        <div className="exam">
          <p>
            Each model has a file of real records, fixed when the network starts and pinned by its hash in the genesis. The file is split once: the training part is used by the
            training steps, and the held-out part is never drawn by any step.
          </p>
          <p>
            During a window, the chain scores the model on held-out records and, side by side, scores a constant guess: always the same answer, the base rate of the training part. When the {W} blocks
            are over, the window closes and both errors are published. The <strong>skill</strong> is one minus the model&rsquo;s error over the guess&rsquo;s error: above zero, the model beat the guess.
          </p>
          <p>
            Scoring starts at block {W}. A window that is still open gives a reading that can still change; the result is the one of the closed window.
          </p>
        </div>
      </Section>

      <Section id="recompute" title="Nothing to take on trust">
        <h3>Whole numbers</h3>
        <p>The training step uses integer arithmetic only, so every processor gets the same result, bit for bit. Two nodes that disagree would split the chain, so this is checked against golden vectors on Windows and Linux.</p>
        <h3>Nothing travels but the block</h3>
        <p>No gradient and no model is sent between nodes. Each node picks the examples from the chain itself, takes the step, and compares the result with what the block commits to.</p>
        <h3>The data is pinned</h3>
        <p>The hash of each data file is written into the chain&rsquo;s state at the genesis. A node holding another file refuses to run, so nobody can quietly swap the lessons.</p>
      </Section>

      <Section id="reserves" title="What each task does and does not say">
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

      <Section id="credits" title="The data the models learn from">
        <ul>
          {DATA_CREDITS.map((c) => (
            <li key={c}>{c}</li>
          ))}
        </ul>
        <p className="text-14">
          The tables themselves, and what each simulates, are on the <Link href="/domains">simulations page</Link>. How a block is made is in <Link href="/how-it-works">how it works</Link>.
        </p>
      </Section>

      <Section id="questions" title="About the AI">
        <Faq items={FAQ} />
      </Section>
    </Page>
  );
}
