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
import { LINK_DEADLINE, MINED, SOURCE_URL } from "@/lib/site";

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
        one simulation at random. Every attempt is a full run of it, and a hash test on the result decides which run wins the block.{" "}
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
        Not with mining hardware. Every block advances the small model of its table by one step, on real public data, and every full node computes that step while it checks the block. The mining work computes none of it, and
        more miners do not train the model faster. Every 720 blocks each model is graded on records it never trained on, against a constant guess,
        and the result is published whatever it is. The score changes no payout and no block, and we promise no result from it.{" "}
        <Link href="/ai" className="underline">
          The AI trained block by block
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
          node uses, on the seed derived from the header’s template and that nonce. The block is valid if the run is a valid one, its hash passes the difficulty of the block
          and the trace digest matches the header. A full node does this for every block, and for every paid share, before it
          accepts the block.
        </p>
        <p>
          A replay costs one simulator run. The <Link href="/mine#cpu-gpu" className="underline">mining guide</Link> reports 1,081 attempts per second on a 24-thread processor for the slowest simulation in the draw, which is
          about 22 milliseconds per attempt per thread; the others take less. A block with {MAX_PAID_SHARES} paid shares is about {MAX_PAID_SHARES + 1} runs.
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
        open source: its source code, with the engines and the table simulators, is published under the Apache License 2.0 in the project&apos;s source repository. The signed packages on the download page are the official builds of that source.
      </p>
    ),
  },
  {
    q: "Who runs the network?",
    a: (
      <p>
        Anyone can run a node or mine. Every full node replays each block, so no committee or other trusted party decides whether a block is valid.
        The rules can change after the launch only by an announced protocol upgrade, which each person who runs a node chooses to install. What a node needs is on the{" "}
        <Link href="/run-a-node" className="underline">
          run your own node
        </Link>{" "}
        page.
      </p>
    ),
  },
  {
    q: "Can the rules change after the launch?",
    a: (
      <>
        <p>
          Yes, by an announced protocol upgrade. A new release of the software states a block from which the new rules apply. It is meant to keep the genesis, the blocks already produced and the
          balances. An ordinary upgrade is announced at least 30 days ahead, with the rules that change, that block, the release and its signature. There is no on-chain vote: each person who
          runs a node chooses whether to install it.
        </p>
        <p>
          A critical security flaw may be fixed on shorter notice, under a strictly limited emergency procedure: the smallest fix only, never a change to the monetary rules or to balances, a
          public report with the proof afterwards, and node operators still choosing. It does not undo what a flaw has already done. It is a written procedure; the code does not enforce it.
        </p>
        <p>
          This is how the science is meant to evolve: the models, their tasks, their data and the domains covered. It is not automatic, and no such upgrade exists today: at the launch, each model
          learns from a fixed data file.
        </p>
        <p>
          The monetary rules are ones the project commits not to change: the {n(MAX_SUPPLY_SWNM)} SWNM cap, the emission and halving schedule, the split between the Development Fund and miners,
          the burns, the testnet program and existing balances. This is a written commitment, backed by the code. It is not a technical impossibility: a new release could change these rules if
          node operators installed it.
        </p>
        <p>
          An upgrade carries a risk. Nodes that do not install it keep the old rules. If miners keep building on those, there are two chains with the same history up to that block, and a
          transaction sent on one may also be accepted on the other. While few people run their own node, their choice carries little weight against the project&apos;s releases.
        </p>
      </>
    ),
  },
  {
    q: "Who controls the tables and the Development Fund?",
    a: (
      <>
        <p>
          Today, the founder. A change to the table registry needs two signatures out of three Table Council keys, and the founder holds all three, as he holds the three keys of the Development
          Fund. Two out of three is not decentralisation when one person holds every key: it is control by one person.
        </p>
        <p>
          The code refuses three things to these keys, as to anyone: deprecating the last table that can still be drawn, adding a table or a new version of one, and giving a draw weight to a
          training-only table. A new table or version takes a coordinated software upgrade.
        </p>
        <p>
          Two keys can still do a lot. They can change the draw weight of any table that has one, to any value above zero, after about three days, so that one table is drawn almost every time.
          They can switch tables off down to the last one, at once in an emergency, and this cannot be undone without a software upgrade. They can replace the Council&apos;s own keys at once, but
          only by keys that each prove they can sign, and always with a spare key; and they can spend its account. They cannot change a consensus rule, the emission or anyone&apos;s balance.
        </p>
        <p>The founder intends to bring in independent key holders progressively. That is an intention, not a feature: there is no date and nothing of it exists today.</p>
      </>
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
        participants who linked their address before the deadline (see the <Link href="/testnet" className="underline">testnet page</Link>); anything not earned or not linked is never created.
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
          winner gets {pct(WINNER_BPS_OF_M)} and {pct(ROUND_POOL_BPS_OF_M)} goes to a share pool. A block pays the shares of its own round that it lists, at most
          {MAX_PAID_SHARES}. Each is worth 1/1,024 of the pool: half goes to the miner of the share, half to the builder of the block. What is not paid stays
          in the pool and stays with the miners.
        </p>
        <p>
          In era 0, a block of {INITIAL_SUBSIDY_SWNM} SWNM pays {FUND.toFixed(2)} to the fund, {WINNER.toFixed(2)} to the winner and {SHARES.toFixed(2)} to the
          share pool. Once the pool has filled, about half of what leaves it goes to builders of blocks, for listing the shares (measured on a development chain over 400 blocks: 65.1 % and 34.9 %). The winner also gets half of the transaction fees; the other half is burned. The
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
          It is set for the life of the network: {pct(DEV_FUND_BPS)} of every subsidy, written into the genesis. The address that receives it is written there too, and no transaction changes it. Of each credit to the fund, 80 % is
          paid to that address after the normal 720-block maturity, and 20 % vests over 262,800 blocks (12 months, rolling) in a locked account that unlocks by itself, and can only be spent
          to sponsor tables until then.
        </p>
        <p>
          Like every reward, it halves every {n(ERA_LENGTH)} blocks with the subsidy. The rate is one of the monetary rules the project commits not to change in any protocol upgrade. That is a
          written commitment backed by the code, not a technical impossibility.
        </p>
      </>
    ),
  },
  {
    q: "Are mining rewards locked?",
    a: (
      <p>
        No. Every block reward and share payout matures after 720 blocks, about 24 hours at the 120-second target, for safety against reorganizations.
        Nothing else is locked.
      </p>
    ),
  },
  {
    q: "What will SWNM be worth?",
    a: <p>We make no statement about prices, and we promise nothing about value. SWNM may lose its value in part or in full.</p>,
  },
  {
    q: "Can I trade SWNM on an exchange?",
    a: (
      <p>
        No exchange lists it today. A first listing is a priority of the <Link href="/roadmap" className="underline">roadmap</Link>, and it depends on the exchanges as well as on us, so we name none and give no
        day. When one is confirmed, it will be announced on this site and on our own channels. What an exchange needs is on the{" "}
        <Link href="/exchanges" className="underline">page for exchanges</Link>.
      </p>
    ),
  },
  {
    q: "Can a company sponsor a simulation?",
    a: (
      <p>
        That is where we are heading. The protocol already has a transaction that lets anyone pay in SWNM to have one simulation drawn more often: half is burned, half goes to the miners of the sponsored blocks.
        No campaign has run yet. Our target is a first pilot by the end of June 2027, subject to technical validation and to partners taking part. See{" "}
        <Link href="/roadmap#sponsored" className="underline">sponsored science</Link>.
      </p>
    ),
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
          Nobody can promise an amount. What you earn depends on your share of the network’s attempts, which changes constantly: the <Link href="/mine#estimate" className="underline">mining guide</Link> gives the average for a machine at the present difficulty. In era 0, for
          each {INITIAL_SUBSIDY_SWNM} SWNM block, the protocol pays {WINNER.toFixed(2)} SWNM to the block winner and {SHARES.toFixed(2)} SWNM into the share pool, which pays the
          shares that blocks list, half to the miner of the share and half to the builder of the block. Electricity and hardware wear are yours.
        </p>
        <p>On a new chain the subsidy ramps up over the first {n(SLOW_START_BLOCKS)} blocks, about 30 days. The coins that ramp skips are never created.</p>
      </>
    ),
  },
  {
    q: "Do I need a pool?",
    a: <p>No. About 64 shares per block are expected on average (at most {MAX_PAID_SHARES} are paid), so a reward does not depend only on finding a block; no income is promised. Pools are allowed all the same: see the next question.</p>,
  },
  {
    q: "Can I run or join a pool?",
    a: (
      <>
        <p>
          Yes, and you do not need to ask us. The chain has no notion of a pool. A pool is an operator that hands out block templates paying the pool’s own
          address, so every share and block its miners find pays the pool, and the pool pays its miners off the chain, by its own accounting. Each member
          installs the official Swanomaly Miner from the <Link href="/download">download page</Link>, or builds it from the open source code, under the{" "}
          <Link href="/legal/miner-licence">miner licence</Link>. A pool must not present a modified build as the official one.
        </p>
        <p>
          To join one, start the miner with <code>--pool &lt;pool address&gt;</code> and your own payout address. The miner then refuses any template that
          does not pay exactly the pool’s address, so you can check that the work you do pays the pool and nobody else. The reference pool caps its fee at 10 %; another pool may charge
          what it wants. To run one, read the <a href={`${SOURCE_URL}/blob/main/docs/POOL-OPERATORS.md`} className="underline" rel="noopener noreferrer">pool operator guide</a>.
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
        Processors on every simulation. NVIDIA graphics cards too: every simulation has a CUDA engine, and on the laptop measured a card is faster on each of them, so mining favours machines with a card. If a package has no engine for your host, the miner warns and uses the processor. Miners run on Windows and Linux. Graphics-card engines need an NVIDIA Turing card or newer: GTX 10xx and older cards have none. A HiveOS archive is published too, but it is not yet tested on a real rig. Run <code>swanomaly-miner benchmark --table 1004</code> to measure your machine. See the{" "}
        <Link href="/mine" className="underline">
          mining guide
        </Link>
        .
      </p>
    ),
  },
  {
    q: "Who computes the AI training step?",
    a: (
      <p>
        Every full node. It is part of the protocol, but mining does not do it (a miner that also runs a full node computes the step as that node). For each block of a table that has a model, every full node runs the same training step, in integer
        arithmetic, on examples derived from the parent block, and the block’s state root commits to the result. Each of the {MINED} simulations in the draw has its model, and one more model, SPA-10, is never mined and takes a step with every block. The model of a simulation that has left the draw is paused. The examples are records of a real
        public data file fixed when the network starts (on the closed public testnet, simulator runs). The model’s accuracy is scored on held-out records against a stated baseline and published in
        windows of 720 blocks: scoring starts at block 720, and the first window ends with block 1,439. Small open models learn modest, verified patterns on real public data, scored on held-out data.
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
        No. The testnet is closed, and tSWNM had no value and is not traded anywhere. Anyone offering to buy or sell tSWNM is running a scam. The{" "}
        <Link href="/testnet#program" className="underline">testnet program</Link> is separate: it pays a fixed share in mainnet SWNM, once, under its own rules.
      </p>
    ),
  },
  {
    q: "Do testnet miners get anything on the mainnet?",
    a: (
      <p>
        Under the published rules of the <Link href="/testnet#program" className="underline">testnet program</Link>: what an address earned on the testnet is
        counted from the first block, and 20 tSWNM earned convert to 1 SWNM (5 %) in the mainnet genesis, with a loyalty bonus, up to a fixed ceiling. Only
        addresses linked to a mainnet address are paid. Links were accepted until {LINK_DEADLINE}: a link that arrived later is not in the genesis. See the <Link href="/testnet" className="underline">testnet page</Link>. It is not a promise of value or of a market.
      </p>
    ),
  },
  {
    q: "Is the mainnet running?",
    a: (
      <p>
        Yes, since 27 December 2026. The <Link href="/status" className="underline">status page</Link> reads it live, and the explorer shows every block. What comes next is on the{" "}
        <Link href="/roadmap" className="underline">roadmap</Link>.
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
          seed would split the chain. All the launch tables pass their golden vectors on one Linux machine and one Windows laptop (processor and NVIDIA engines). No other hardware or operating system has been checked.
        </li>
        <li>The cost of a replay is known from one computer only, about 22 milliseconds per thread on the slowest simulation. It has not been measured on small or old machines.</li>
        <li>Where a table’s model was compared with real data, some tails are deeper than the historical record: those tables are stress ranges for rare scenarios, not forecasts.</li>
        <li>The on-chain model is built into the protocol, but it has sat few exams: scoring starts at block 720, one exam every 720 blocks. Earlier tests of the training on simulator runs measured a very small benefit. The real-data tasks are modest patterns, scored on held-out records: the Kepler task says what the archive decided for stars held out at random and is not a prospective test, and no task finds a planet. A model decides and confirms nothing.</li>
        <li>Creating an account is cheap: the fee floor is 10 cygnets per byte (at least 1,780 cygnets for a classical transfer of 178 bytes, 54,390 for a hybrid one of 5,439 bytes) and there is no minimum balance, so state growth is limited only by that fee.</li>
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
      <PageHero title="Questions, answered plainly" lead="Short answers, no promises. If something is not proven yet, we say so.">
        {SECTIONS.map(([id, label]) => (
          <a key={id} className="v-btn" href={`#${id}`}>
            {label}
          </a>
        ))}
      </PageHero>
      <Section id="basics" title="Basics">
        <Faq items={BASICS} />
      </Section>
      <Section id="coin" title="SWNM">
        <Faq items={COIN} />
      </Section>
      <Section id="mining" title="Earning and hardware">
        <Faq items={MINING} />
      </Section>
      <Section id="testnet" title="Testnet and mainnet">
        <Faq items={TESTNET} />
      </Section>
      <Section id="limits" title="Limits">
        <Faq items={LIMITS} />
      </Section>
    </Page>
  );
}
