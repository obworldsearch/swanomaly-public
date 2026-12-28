// Supply (tokenomics, ADR 0106): the amounts the chain reports at its tip, in SWNM, nothing derived beyond a ratio and one
// subtraction (what is not circulating). A figure the API does not answer is unknown, never 0. On the testnet the same
// figures describe test coins: the page says so.
import type { Metadata } from "next";

import { Amount, Badge, StatTile } from "@swanomaly/ui/components";
import type { Supply } from "@swanomaly/sdk";

import { Draw } from "@/components/Draw";
import { PageHead } from "@/components/PageHead";
import { DataTable, type Col } from "@/components/DataTable";
import { api } from "@/lib/api";
import { figure } from "@/lib/format";
import { detectNetwork } from "@/lib/net-load";

import "../net.css";
import { LoadError } from "@/components/Phase";

export const metadata: Metadata = { title: "Supply" };
export const dynamic = "force-dynamic";

interface Line {
  label: string;
  what: string;
  value: number;
  group: "Supply" | "Held back" | "Protocol pools";
}

function lines(s: Supply): Line[] {
  return [
    { group: "Supply", label: "Maximum supply", what: "The cap fixed by the protocol. No rule creates more.", value: s.max_supply },
    { group: "Supply", label: "Mining ceiling", what: "The most that mining can ever create.", value: s.mining_ceiling },
    { group: "Supply", label: "Mined so far", what: "Created by block subsidies since the genesis block.", value: s.mined_supply },
    { group: "Supply", label: "Created in total", what: "Every coin created so far, from mining and the testnet programme.", value: s.created_supply },
    { group: "Supply", label: "Total supply", what: "Created minus burned.", value: s.total_supply },
    { group: "Supply", label: "Circulating supply", what: "Total supply minus the amounts still vesting and the protocol pools below (ADR 0106).", value: s.circulating_supply },
    { group: "Supply", label: "Burned", what: "Removed for good: half of every transaction fee and half of every table sponsorship go to the burn account.", value: s.burned },
    { group: "Held back", label: "Development Fund, still vesting", what: "The locked part of the fund's share: 20 % of each credit vests over 262,800 blocks and unlocks by itself.", value: s.founder_vesting_locked },
    { group: "Held back", label: "Testnet programme, still vesting", what: "Payouts of the testnet programme that have not unlocked yet.", value: s.testnet_vesting_locked },
    { group: "Held back", label: "Loyalty bonuses, still vesting", what: "Loyalty bonuses that have not unlocked yet.", value: s.loyalty_locked },
    { group: "Protocol pools", label: "Sponsorship pool", what: "Coins that sponsors put behind tables.", value: s.sponsorship_pool },
    { group: "Protocol pools", label: "Share pool", what: "The reserve that pays shares: each share a block lists takes 1/1,024 of it.", value: s.round_pool },
    { group: "Protocol pools", label: "Fund operations balance", what: "The free part of the Development Fund's share. It is public and counts as circulating.", value: s.operations_balance },
  ];
}

const COLUMNS: Col<Line>[] = [
  { id: "label", header: "Figure", cell: (l) => l.label },
  { id: "what", header: "What it is", cell: (l) => <span className="net-why">{l.what}</span> },
  { id: "value", header: "Amount", numeric: true, cell: (l) => <Amount value={l.value} /> },
];

const GROUPS = { Supply: "Supply figures", "Held back": "Still vesting", "Protocol pools": "Pools and operations" } as const;

export default async function SupplyPage() {
  const [s, net] = await Promise.all([api().supply().catch(() => null), detectNetwork()]);
  const mined = s && s.mining_ceiling > 0 ? (s.mined_supply / s.mining_ceiling) * 100 : null;
  // One subtraction of two figures the API gives: what exists but does not circulate. Never negative.
  const held = s ? Math.max(0, s.total_supply - s.circulating_supply) : null;
  const pctOf = (n: number, of: number) => (of > 0 ? Math.min(100, (n / of) * 100) : 0);
  return (
    <>
      <PageHead
        crumbs={[{ label: "Overview", href: "/" }, { label: "Wallets", href: "/wallets" }, { label: "Supply" }]}
        title={<>Supply {net && net.id !== "mainnet" ? <Badge tone="neutral">{net.label}</Badge> : null}</>}
        lede={
          <>
            The amounts the chain reports at its tip{s ? `, block ${figure(s.height)}` : ""}. Every figure is read from public chain data.
            {net?.id === "testnet" ? " These are testnet coins: they have no value and exist only to test the network." : ""}
          </>
        }
      />
      <div className="v-sec is-tight v-in">
      {s === null ? (
        <LoadError title="The supply figures did not load" headingLevel={2}>
          The explorer could not reach the public API. Nothing is shown rather than a guess. Reload the page to try again.
        </LoadError>
      ) : (
        <>
          <section className="net-hero" data-variant="band" aria-labelledby="cap-h">
            <div className="net-cap">
              <h2 id="cap-h" className="t-h3">
                Maximum supply
              </h2>
              <p className="net-cap__fig">
                <Amount value={s.max_supply} size="lg" />
              </p>
              <p className="net-cap__sub">A hard cap written into the protocol. Coins come only from block subsidies, so supply grows block by block and never passes it.</p>
              {held !== null ? (
                <>
                  <Draw
                    className="net-meter"
                    box="0 0 100 4"
                    label={`Of the maximum supply, ${pctOf(s.circulating_supply, s.max_supply).toFixed(4)} percent circulates and ${pctOf(held, s.max_supply).toFixed(4)} percent exists but is held back`}
                    shapes={[
                      ["rect", { className: "net-meter__track", x: 0, y: 0, width: 100, height: 4, rx: 2 }],
                      ["rect", { className: "net-meter__b", x: 0, y: 0, width: Math.max(s.total_supply > 0 ? 0.8 : 0, pctOf(s.total_supply, s.max_supply)), height: 4, rx: 2 }],
                      ["rect", { className: "net-meter__a", x: 0, y: 0, width: Math.max(s.circulating_supply > 0 ? 0.8 : 0, pctOf(s.circulating_supply, s.max_supply)), height: 4, rx: 2 }],
                    ]}
                  />
                  <ul className="net-meter__legend" role="list">
                    <li className="is-a">
                      <i aria-hidden="true" />
                      Circulating <Amount value={s.circulating_supply} />
                    </li>
                    <li className="is-b">
                      <i aria-hidden="true" />
                      Held back (vesting and protocol pools) <Amount value={held} />
                    </li>
                    <li>
                      <i aria-hidden="true" />
                      Not created yet <Amount value={Math.max(0, s.max_supply - s.total_supply)} />
                    </li>
                  </ul>
                </>
              ) : null}
            </div>
          </section>
          <section className="ex-figures ex-figures--page ex-figures--amounts" aria-label="Supply at a glance">
            <StatTile size="lg" label="Circulating supply" value={<Amount value={s.circulating_supply} size="lg" />} />
            <StatTile size="lg" label="Total supply" value={<Amount value={s.total_supply} size="lg" />} />
            <StatTile size="lg" label="Burned" value={<Amount value={s.burned} size="lg" />} />
            <StatTile size="lg" label="Mined so far" value={<Amount value={s.mined_supply} size="lg" />} />
          </section>
          {mined !== null ? (
            <section className="card" aria-labelledby="ceiling-h">
              <div className="card-head">
                <div>
                  <h2 id="ceiling-h" className="t-h2">
                    Mined against the mining ceiling
                  </h2>
                  <p className="card-note">
                    <Amount value={s.mined_supply} /> of a ceiling of <Amount value={s.mining_ceiling} />: {mined < 0.01 ? "under 0.01" : mined.toFixed(2)} %.
                  </p>
                </div>
              </div>
              <Draw
                className="ex-meter"
                box="0 0 100 4"
                label={`Mined so far is ${mined.toFixed(4)} percent of the mining ceiling`}
                shapes={[
                  ["rect", { className: "ex-meter__track", x: 0, y: 0, width: 100, height: 4, rx: 2 }],
                  ["rect", { className: "ex-meter__fill", x: 0, y: 0, width: Math.max(0.8, Math.min(100, mined)), height: 4, rx: 2 }],
                ]}
              />
            </section>
          ) : null}
          <section className="card net-cap" aria-labelledby="split-h">
            <h2 id="split-h" className="t-h2">
              Where each block&apos;s new coins go
            </h2>
            <p className="t-lead">
              Every subsidy is split: 10 % to the Development Fund, for life, and 90 % to miners. Of the miners&apos; 90 %, the block winner earns 30 % plus half of the fees, and 70 % goes to a share pool. A block pays the shares of its own round that it lists, each worth 1/1,024 of the pool, half to the miner of the share and half to the builder of the block. The other half of the fees is burned. The fund pays one fixed wallet set in the genesis block, so the amounts it receives are public on every block.
            </p>
            <p className="card-note">This is how the protocol splits coins, not a promise of any amount, price or return.</p>
          </section>
          <section aria-labelledby="all-h" className="ex-stack-sm">
            <h2 id="all-h" className="t-h2">
              Every figure
            </h2>
            {(Object.keys(GROUPS) as (keyof typeof GROUPS)[]).map((g) => (
              <DataTable key={g} caption={GROUPS[g]} hideCaption={false} columns={COLUMNS} rows={lines(s).filter((l) => l.group === g)} getKey={(l) => l.label} density="compact" />
            ))}
          </section>
        </>
      )}
      </div>
    </>
  );
}
