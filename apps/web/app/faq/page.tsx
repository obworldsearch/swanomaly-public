// FAQ (§17.2): answers drawn from the founder-approved public wording. No price, no yield, no discovery claim, no comparison with other projects.
import type { Metadata } from "next";
import Link from "next/link";

import {
  DEV_FUND_BPS,
  ERA_LENGTH,
  INITIAL_SUBSIDY_SWNM,
  MAX_PAID_SHARES,
  MAX_SUPPLY_SWNM,
  MINER_BPS,
  ROUND_POOL_BPS_OF_M,
  SLOW_START_BLOCKS,
  WINNER_BPS_OF_M,
} from "@swanomaly/ui";

import { Faq, Page, PageHero, Section } from "@/components/blocks";

export const metadata: Metadata = { title: "FAQ", description: "Answers to the questions people ask about Swanomaly, its mining, SWNM and the testnet." };

const n = (x: number) => x.toLocaleString("en-US");
const pct = (bps: number) => `${bps / 100} %`;
// Era 0 split of one subsidy (ADR 0140): Development Fund, miner portion M, block winner and share pool.
const FUND = (INITIAL_SUBSIDY_SWNM * DEV_FUND_BPS) / 10_000;
const MINERS = (INITIAL_SUBSIDY_SWNM * MINER_BPS) / 10_000;
const WINNER = (MINERS * WINNER_BPS_OF_M) / 10_000;
const SHARES = (MINERS * ROUND_POOL_BPS_OF_M) / 10_000;

const BASICS = [
  {
    q: "What is Swanomaly?",
    a: (
      <p>
        A proof-of-work blockchain whose mining runs deterministic scientific simulations and explores rare scenarios in them. Each block, the protocol draws
        one simulation table at random; the attempt that finds an event rarer than the difficulty, and passes a hash condition, wins the block.{" "}
        <Link href="/how-it-works" className="underline">
          How it works
        </Link>
        .
      </p>
    ),
  },
  {
    q: "Does mining train an AI?",
    a: (
      <p>
        Yes. Every block also trains the small model of its table, on real public data, and every node recomputes the step. Every 720 blocks each model is graded on records it never trained on, against a constant guess,
        and the result is published whatever it is. The score changes no payout and no block, and we promise no result from it.{" "}
        <Link href="/ai" className="underline">
          The AI trained by the miners
        </Link>
        .
      </p>
    ),
  },
  {
    q: "What is a hybrid address?",
    a: (
      <p>
        An address that needs two signatures to spend: one classical (Ed25519) and one post-quantum (ML-DSA-65). It starts with swnm1 on the mainnet. If a future computer broke one of the two, the other would still
        protect the coins. The keys are made and kept on your device, and a 24-word recovery phrase brings them back.{" "}
        <Link href="/wallet" className="underline">
          Wallets
        </Link>
        .
      </p>
    ),
  },
  {
    q: "Is this a forecast of real events?",
    a: <p>No. Results are simulation-based insight, not real-world forecasts. A rare scenario produced by a model is not a scientific finding, and none is claimed.</p>,
  },
  {
    q: "Can I see what my simulations found?",
    a: (
      <p>
        Yes, like everyone else: a winning attempt is public, and you can replay it with the table’s engine. Your app shows your shares, blocks and rewards.
        Miners get their rewards and no right over any result, and a discovery is never announced by the protocol, by miners or by a model score: only the
        founder confirms one.
      </p>
    ),
  },
  {
    q: "Can I check a block myself?",
    a: (
      <>
        <p>
          Yes. The block header carries the nonce of the winning attempt and its trace digest, in the clear. Run the table’s engine, the same signed package a
          node uses, on the seed derived from the header’s template and that nonce. The block is valid if the event is rare enough for the block’s rarity
          level, the hash condition holds and the trace digest matches the header. A full node does this for every block, and for every paid share, before it
          accepts the block.
        </p>
        <p>
          A replay costs one simulator run. The specification estimates about 10 ms of one processor core on the slowest tables, a figure still to be
          measured. The <Link href="/mine#cpu-gpu" className="underline">mining guide</Link> reports 643 and 1,081 attempts per second on a 24-thread processor for the two slowest launch tables, which is
          tens of milliseconds per attempt per thread. A block with {MAX_PAID_SHARES} paid shares is about {MAX_PAID_SHARES + 1} runs. A public archive
          of winning attempts, served by the explorer, is planned.
        </p>
      </>
    ),
  },
  {
    q: "What do I lose by publishing results?",
    a: (
      <>
        <p>
          Nothing is hidden by design. When your attempt wins, its nonce and trace digest are in the block header, and every node replays the paid shares, so
          your attempts are public. That is the design: it is how anyone can check the chain without trusting a committee.
        </p>
        <p>
          Your reward is not at risk from it. The miner address is part of the template the seed comes from, so nobody can move your attempt to another
          address. What you do not get is any right over a result: miners get their rewards and nothing else. Making a discovery claim is a founder-only action.
          The protocol and the miners never announce one, and a public attempt, or a model score, is not a discovery.
        </p>
      </>
    ),
  },
  {
    q: "Is the miner open source?",
    a: (
      <p>
        The protocol rules are published, and you can verify blocks, rewards, burns and the founder share yourself from a node or the explorer, and replay any winning attempt. The miner is
        closed-source under a licence, because it carries the simulation engines.
      </p>
    ),
  },
  {
    q: "Who runs the network?",
    a: (
      <p>
        Anyone can run a node or mine. Every full node replays each block, so no committee or other trusted party decides whether a block is valid.
        Consensus rules are fixed at genesis: a change to one would mean a new network with a new genesis, announced in advance.
      </p>
    ),
  },
];

const COIN = [
  {
    q: "What is SWNM?",
    a: (
      <p>
        The native coin. It pays block rewards, share payouts and transaction fees, and funds table sponsorships. At most {n(MAX_SUPPLY_SWNM)} SWNM can ever
        exist. SWNM gives no right to profits, revenue, assets, governance or results of the project.{" "}
        <Link href="/token" className="underline">
          The SWNM page
        </Link>
        .
      </p>
    ),
  },
  {
    q: "Was there a token sale, an ICO or a premine?",
    a: (
      <p>
        No founder premine and no ICO. Coins are created by mining, block by block. Up to 1 % of the supply (200,000 SWNM at most) is reserved for testnet
        participants who claim it, under rules published before that programme opens; anything not claimed is never created.
      </p>
    ),
  },
  {
    q: "What does the founder get?",
    a: (
      <>
        <p>
          Nothing is premined. The project receives a Development Fund of 10 % of every block reward, for life, earned block by block like any other reward.
          It pays for servers, development of the software and the tables, and security work.
        </p>
        <p>
          80 % of it is paid to one fixed fund address, set in the genesis, after the normal 24-hour maturity. 20 % vests linearly over 12 months (262,800 blocks) in a locked account, and each unlocked part
          moves to the same address by itself. The address is public and the explorer shows it like any other, so anyone can follow it. Like every reward, the fund halves every {n(ERA_LENGTH)} blocks.
        </p>
        <p>
          It is a visible cost to miners and we state it openly: of each {INITIAL_SUBSIDY_SWNM} SWNM block in era 0, {FUND.toFixed(2)} SWNM goes to the fund and{" "}
          {MINERS} SWNM to miners. We promise no return from any of it.
        </p>
      </>
    ),
  },
  {
    q: "Who gets the money?",
    a: (
      <>
        <p>
          Every block subsidy is split: {pct(DEV_FUND_BPS)} to the Development Fund and {pct(MINER_BPS)} to miners. Of the miners’ {pct(MINER_BPS)}, the block
          winner gets {pct(WINNER_BPS_OF_M)} and {pct(ROUND_POOL_BPS_OF_M)} goes to a share pool. The pool is paid in the next block to the paid shares: the
          lowest tickets of the round, at most {MAX_PAID_SHARES} shares per block. A pool that is not paid, for example when a round has no paid share, is carried into the
          next block’s pool and stays with the miners.
        </p>
        <p>
          In era 0, a block of {INITIAL_SUBSIDY_SWNM} SWNM pays {FUND.toFixed(2)} to the fund, {WINNER.toFixed(2)} to the winner and {SHARES.toFixed(2)} to the
          shares. The winner also gets half of the transaction fees; the other half is burned. There is no Discovery Pool and no Discovery Bonus: the
          protocol never pays or announces a discovery.
        </p>
      </>
    ),
  },
  {
    q: "Is the Development Fund permanent?",
    a: (
      <>
        <p>
          It is set for the life of the network: {pct(DEV_FUND_BPS)} of every subsidy, fixed at genesis. The address that receives it is fixed in the genesis too. Of each credit to the fund, 80 % is
          paid to that address after the normal 720-block maturity, and 20 % vests over 262,800 blocks (12 months, rolling) in a locked account that unlocks by itself, and can only be spent
          to sponsor tables until then.
        </p>
        <p>
          Like every reward, it halves every {n(ERA_LENGTH)} blocks with the subsidy. The rate cannot be changed afterwards: a different rate would mean a new
          network with a new genesis, announced in advance.
        </p>
      </>
    ),
  },
  {
    q: "Are mining rewards locked?",
    a: (
      <p>
        No. Every block reward and share payout matures after 720 blocks, about 24 hours at the 120-second target, for safety against reorganisations.
        Nothing else is locked.
      </p>
    ),
  },
  {
    q: "What will SWNM be worth?",
    a: <p>We make no statement about prices or trading, and we promise nothing about value. SWNM may lose its value in part or in full.</p>,
  },
  {
    q: "Is mining an investment?",
    a: (
      <p>
        No. Mining is running software that is paid in protocol rewards in SWNM. SWNM may lose its value in part or in full, may not be transferable and may
        not be liquid. Nothing on this site is financial advice. Read the{" "}
        <Link href="/legal/risk" className="underline">
          risk disclosure
        </Link>
        .
      </p>
    ),
  },
];

const MINING = [
  {
    q: "How much will I earn?",
    a: (
      <>
        <p>
          We cannot tell you, and we promise nothing. What you earn depends on your share of the network’s attempts, which changes constantly. In era 0, for
          each {INITIAL_SUBSIDY_SWNM} SWNM block, the protocol pays {WINNER.toFixed(2)} SWNM to the block winner and {SHARES.toFixed(2)} SWNM shared equally among the round’s paid
          shares. Electricity and hardware wear are yours.
        </p>
        <p>On a new chain the subsidy ramps up over the first {n(SLOW_START_BLOCKS)} blocks, about 30 days. The coins that ramp skips are never created.</p>
      </>
    ),
  },
  {
    q: "Do I need a pool?",
    a: <p>No. About 64 shares are paid in every block (up to {MAX_PAID_SHARES}), so small miners are paid often. Pools are allowed all the same: see the next question.</p>,
  },
  {
    q: "Can I run or join a pool?",
    a: (
      <>
        <p>
          Yes, and you do not need to ask us. The chain has no notion of a pool. A pool is an operator that hands out block templates paying the pool’s own
          address, so every share and block its miners find pays the pool, and the pool pays its miners off the chain, by its own accounting. Each member
          installs the unmodified Swanomaly Miner from the <Link href="/download">download page</Link> and accepts its{" "}
          <Link href="/legal/miner-licence">licence</Link>. A pool may not redistribute, modify or resell the Software.
        </p>
        <p>
          To join one, start the miner with <code>--pool &lt;pool address&gt;</code> and your own payout address. The miner then refuses any template that
          does not pay exactly the pool’s address, so you can check that the work you do pays the pool and nobody else. The reference pool, which is being
          written with an operator guide, caps its fee at 10 %; another pool may charge what it wants.
        </p>
        <p>
          Trusting a pool is a risk. The check above protects the work, not the payouts: once the pool is paid, whether and how much it pays you is up to its
          operator, and the chain cannot force it. Choose an operator you have reason to trust, and read how it counts shares.
        </p>
      </>
    ),
  },
  {
    q: "Which hardware works?",
    a: (
      <p>
        Processors on every table. NVIDIA graphics cards too, in principle: all seven mainnet launch tables have a CUDA engine in their sources and a card is much faster on each of them, but the signed packages published so far carry the processor engine only, so today the miner uses the processor (with --gpu it warns and falls back). Once the packages carry the NVIDIA engines, mining will favour machines with a GPU. Miners run on Windows (a native program, in test), Linux and
        HiveOS. Run <code>swanomaly-miner benchmark --table 1003</code> to measure your machine. See the{" "}
        <Link href="/mine" className="underline">
          mining guide
        </Link>
        .
      </p>
    ),
  },
  {
    q: "Does mining train an AI?",
    a: (
      <p>
        Yes, it is part of the protocol. For each block of a table that has a model, every node re-runs the same training step, in integer
        arithmetic, on examples derived from the parent block, and the block’s state root commits to the result. On the seven mainnet launch tables the examples are records of a real
        public data file fixed when the network starts (on the public testnet, simulator runs). The model’s accuracy is scored on held-out records against a stated baseline and published in
        windows of 720 blocks: scoring starts at block 720, so no score exists yet. Small open models learn modest, verified patterns on real public data, scored on held-out data.
        We promise no result from it, and a model score is never a discovery.
      </p>
    ),
  },
];

const TESTNET = [
  {
    q: "Is tSWNM worth anything?",
    a: (
      <p>
        No. tSWNM has no value and is not traded anywhere. Anyone offering to buy or sell tSWNM is running a scam. The{" "}
        <Link href="/testnet#program" className="underline">testnet program</Link> is separate: it pays a fixed share in mainnet SWNM, once, under its own rules.
      </p>
    ),
  },
  {
    q: "Do testnet miners get anything on the mainnet?",
    a: (
      <p>
        Under the published rules of the <Link href="/testnet#program" className="underline">testnet program</Link>: what an address earned on the testnet is
        counted from the first block, and 20 tSWNM earned convert to 1 SWNM (5 %) when the mainnet starts, with a loyalty bonus, up to a fixed ceiling. Only
        addresses linked to a mainnet address are paid. It is not a promise of value or of a market, and if the mainnet does not launch nothing is paid.
      </p>
    ),
  },
  {
    q: "When is the mainnet?",
    a: (
      <p>
        There is no date. The mainnet starts only when the published conditions are met: every table signed, fourteen
        consecutive days on target and zero consensus faults. When they are met, the date and hour will be announced in advance; we give none before then. <Link href="/roadmap" className="underline">Roadmap</Link>.
      </p>
    ),
  },
  {
    q: "What if I find a bug?",
    a: (
      <p>
        Report it. A security problem goes through the{" "}
        <Link href="/security" className="underline">
          security page
        </Link>
        , privately; other bugs through the{" "}
        <Link href="/contact" className="underline">
          contact page
        </Link>
        .
      </p>
    ),
  },
];

const LIMITS = [
  {
    q: "What is not proven yet?",
    a: (
      <ul className="list-disc pl-24">
        <li>The replay rules are new and have not had an external review yet.</li>
        <li>
          Every node must obtain the same result as the miner for every seed, on every processor and operating system. Two engines that disagree on one
          seed would split the chain. The gate that makes Windows and Linux builds pass the same golden vectors is still being built.
        </li>
        <li>The cost of replaying an attempt is an estimate from the specification and has not been measured on every table yet.</li>
        <li>Where a table’s model was compared with real data, some tails are deeper than the historical record: those tables are stress ranges for rare scenarios, not forecasts.</li>
        <li>The model trained by mining is built into the protocol, but its accuracy is not measured on this network yet: scoring starts at block 720. Earlier tests of mined training on simulator runs measured a very small benefit. The real-data tasks of the seven mainnet launch tables are modest patterns, scored on held-out records: the Kepler task says what the archive decided for stars held out at random and is not a prospective test, and no task finds a planet. It only proposes and never decides.</li>
        <li>Creating an account is cheap: a plain transfer has a fee floor of 1,760 cygnets and there is no minimum balance, so state growth is limited only by that fee.</li>
        <li>The usefulness of the network is not demonstrated. It is an exploration of rare scenarios, not a discovery claim.</li>
      </ul>
    ),
  },
];

const SECTIONS: ReadonlyArray<readonly [string, string]> = [
  ["basics", "Basics"],
  ["coin", "SWNM"],
  ["mining", "Earning and hardware"],
  ["testnet", "Testnet and mainnet"],
  ["limits", "Limits"],
];

export default function FaqPage() {
  return (
    <Page>
      <PageHero eyebrow="FAQ" title="Questions, answered plainly" lead="Short answers, no promises. If something is not proven yet, we say so." seed={9}>
        <nav className="jump" aria-label="Sections of this page">
          {SECTIONS.map(([id, label]) => (
            <a key={id} href={`#${id}`}>
              {label}
            </a>
          ))}
        </nav>
      </PageHero>
      <Section id="basics" eyebrow="The project" title="Basics">
        <Faq items={BASICS} />
      </Section>
      <Section id="coin" eyebrow="The coin" title="SWNM">
        <Faq items={COIN} />
      </Section>
      <Section id="mining" eyebrow="Mining" title="Earning and hardware">
        <Faq items={MINING} />
      </Section>
      <Section id="testnet" eyebrow="The testnet" title="Testnet and mainnet">
        <Faq items={TESTNET} />
      </Section>
      <Section id="limits" eyebrow="Honesty" title="Limits">
        <Faq items={LIMITS} />
      </Section>
    </Page>
  );
}
