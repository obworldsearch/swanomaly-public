// SWNM (§17.2, §6.11, §6.12): supply cap, halving schedule, allocation and burns, from the protocol
// constants (checked against the chain's parameters by the @swanomaly/ui tests).
import type { Metadata } from "next";
import Link from "next/link";

import {
  DEV_FUND_BPS,
  ERA_LENGTH,
  FEE_BURN_BPS,
  INITIAL_SUBSIDY_SWNM,
  MAX_MINED_SWNM,
  MAX_PAID_SHARES,
  MAX_SUPPLY_SWNM,
  MINER_BPS,
  ROUND_POOL_BPS_OF_M,
  SLOW_START_BLOCKS,
  SLOW_START_INITIAL_BPS,
  SLOW_START_UNEMITTED_CYGNETS,
  CYGNETS_PER_SWNM,
  TARGET_BLOCK_TIME,
  TESTNET_ALLOCATION_SWNM,
  WINNER_BPS_OF_M,
  eraYears,
} from "@swanomaly/ui";

import { Callout, Figures, Page, PageHero, Section } from "@/components/blocks";
import { RewardDiagram } from "@/components/Diagrams";
import { FUND_PAYOUT_ADDRESS } from "@/lib/site";

import "../wow.css";

export const metadata: Metadata = { title: "SWNM", description: "The SWNM supply cap, the halving schedule, where each block's subsidy goes and what is burned." };

const n = (x: number) => x.toLocaleString("en-US");
const pct = (bps: number) => `${bps / 100} %`;

/** The staircase of the halving: one bar per era, the first at full height. */
function Halving({ eras }: { eras: ReadonlyArray<{ era: number; subsidy: number }> }) {
  const W = 600;
  const H = 170;
  const top = 26;
  const gap = 12;
  const bw = (W - gap * (eras.length - 1)) / eras.length;
  return (
    <svg className="halving" viewBox={`0 0 ${W} ${H + top + 34}`} role="img" aria-label={`Subsidy per block by era: ${eras.map((e) => `era ${e.era}, ${e.subsidy} SWNM`).join("; ")}.`} focusable="false">
      {eras.map((e, i) => {
        const h = (e.subsidy / INITIAL_SUBSIDY_SWNM) * H;
        const x = i * (bw + gap);
        return (
          <g key={e.era}>
            <rect className="hv-bar" x={x} y={top + H - h} width={bw} height={h} rx="4" />
            <text className="hv-val" x={x + bw / 2} y={top + H - h - 8} textAnchor="middle">
              {e.subsidy}
            </text>
            <text className="hv-lab" x={x + bw / 2} y={top + H + 22} textAnchor="middle">
              Era {e.era}
            </text>
          </g>
        );
      })}
      <line className="hv-axis" x1="0" y1={top + H} x2={W} y2={top + H} />
    </svg>
  );
}

export default function Token() {
  const eras = Array.from({ length: 6 }, (_, e) => ({
    era: e,
    from: e * ERA_LENGTH,
    subsidy: INITIAL_SUBSIDY_SWNM / 2 ** e,
  }));
  const b = INITIAL_SUBSIDY_SWNM;
  const df = (b * DEV_FUND_BPS) / 10_000;
  const m = b - df;
  return (
    <Page>
      <PageHero
        eyebrow="SWNM"
        title="A fixed supply, created by mining"
        lead={`The supply is capped at ${n(MAX_SUPPLY_SWNM)} SWNM. Coins are created block by block, and the subsidy halves every ${n(ERA_LENGTH)} blocks.`}
        seed={29}
      />

      <Section id="supply" eyebrow="Supply" title="The cap, and what can fill it">
        <Figures
          items={[
            ["Maximum supply", `${n(MAX_SUPPLY_SWNM)}`, "SWNM, ever"],
            ["Can be mined", `${n(MAX_MINED_SWNM)}`, "SWNM over the chain’s life"],
            ["Testnet participants", `${n(TESTNET_ALLOCATION_SWNM)}`, "SWNM at most, for those who claim it"],
            ["One SWNM is", `${n(CYGNETS_PER_SWNM)}`, "cygnets, the smallest unit"],
          ]}
        />
        <p>What is not claimed is never created.</p>
      </Section>

      <Section id="halving" eyebrow="Halving" title="Halving schedule">
        <div className="split">
          <div className="pg-body">
            <p>
              The block subsidy is {INITIAL_SUBSIDY_SWNM} SWNM and halves every {n(ERA_LENGTH)} blocks, about {eraYears().toFixed(1)} years at one block every {TARGET_BLOCK_TIME / 60} minutes. On
              mainnet it first rises from {(INITIAL_SUBSIDY_SWNM * SLOW_START_INITIAL_BPS) / 10_000} to {INITIAL_SUBSIDY_SWNM} SWNM over the first {n(SLOW_START_BLOCKS)} blocks (about 30 days). The{" "}
              {n(SLOW_START_UNEMITTED_CYGNETS / CYGNETS_PER_SWNM)} SWNM skipped this way are never created.
            </p>
            <div className="table-scroll" tabIndex={0} role="region" aria-label="Subsidy per era">
              <table className="ledger">
                <caption className="sr-only">Subsidy per block, by era</caption>
                <thead>
                  <tr>
                    <th scope="col">Era</th>
                    <th scope="col" className="num">
                      From block
                    </th>
                    <th scope="col" className="num">
                      Subsidy per block
                    </th>
                  </tr>
                </thead>
                <tbody>
                  {eras.map((e) => (
                    <tr key={e.era}>
                      <th scope="row">{e.era}</th>
                      <td className="num">{n(e.from)}</td>
                      <td className="num">{e.subsidy} SWNM</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          </div>
          <div className="dg-frame">
            <Halving eras={eras} />
          </div>
        </div>
      </Section>

      <Section id="split" eyebrow="Where it goes" title="Where each block’s subsidy goes">
        <div className="split">
          <div className="pg-body">
            <ul>
              <li>Development Fund (the founder’s share, for life): {pct(DEV_FUND_BPS)}</li>
              <li>Miners: {pct(MINER_BPS)}, the miner portion, split as follows</li>
              <li>Block winner: {pct(WINNER_BPS_OF_M)} of the miner portion</li>
              <li>
                Shares of the round: {pct(ROUND_POOL_BPS_OF_M)} of the miner portion, paid in the next block to the paid shares (at most {MAX_PAID_SHARES} per block)
              </li>
            </ul>
          </div>
          <div className="dg-frame">
            <RewardDiagram />
          </div>
        </div>
        <p>
          In era 0 a block of {b} SWNM gives {df.toFixed(2)} SWNM to the Development Fund, {((m * WINNER_BPS_OF_M) / 10_000).toFixed(2)} SWNM to the winner and {((m * ROUND_POOL_BPS_OF_M) / 10_000).toFixed(2)} SWNM to the
          shares. The part of the share pool that is not paid, for example when a round has no paid share, is carried into the next block’s share pool and stays with the miners.
        </p>
        <p>There is no Discovery Pool and no Discovery Bonus. The protocol never pays or announces a discovery: only the founder confirms one.</p>
      </Section>

      <Section id="fund" eyebrow="The fund wallet" title="Where the Development Fund lands">
        <p>
          The fund share of every block ({pct(DEV_FUND_BPS)}) is public from the first block. It does not sit in a hidden account: one fixed address, set once in the genesis, receives it, and the explorer shows
          it like any other address.
          {FUND_PAYOUT_ADDRESS ? (
            <>
              {" "}
              That address is <code>{FUND_PAYOUT_ADDRESS}</code>.
            </>
          ) : (
            " The address is published here and in the explorer with the genesis."
          )}
        </p>
        <div className="fund-bar" role="img" aria-label="Eighty percent of the fund share is paid to the fund address after 720 blocks; twenty percent is locked and unlocks block by block over 262,800 blocks.">
          <span />
          <span />
        </div>
        <ul className="fund" role="list">
          <li>
            <span className="fund-n">80 %</span>
            <p className="fund-t">Paid after 720 blocks</p>
            <p>Each block&rsquo;s operations part reaches the fund address after the same 720-block maturity as any mined coin.</p>
          </li>
          <li>
            <span className="fund-n">20 %</span>
            <p className="fund-t">Locked, then released</p>
            <p>This part stays in a locked account and unlocks in equal steps over 262,800 blocks. Each unlocked part moves to the fund address by itself, with no signature.</p>
          </li>
          <li>
            <span className="fund-n">1</span>
            <p className="fund-t">Address, fixed for life</p>
            <p>No transaction can change it, and the rate of {pct(DEV_FUND_BPS)} cannot change either. Both are written into the genesis, as every other rule.</p>
          </li>
        </ul>
      </Section>

      <Section id="burns" eyebrow="Burns" title="What is burned">
        <p>{pct(FEE_BURN_BPS)} of every transaction fee is burned; the other half goes to the block winner.</p>
        <Callout tone="risk" title="Not a price, not advice">
          <p>
            SWNM may lose its value in part or in full, and gives no right to profits, revenue, assets or results. These figures are the protocol rules, not a forecast of any price. On the
            public testnet the coin is tSWNM and has no value. Read the <Link href="/legal/risk">risk disclosure</Link>.
          </p>
        </Callout>
      </Section>
    </Page>
  );
}
