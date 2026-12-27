"use client";
// The overview: the live chain headline (height, block time, hashrate estimate, active tables, paid shares), the stream of
// blocks as they arrive, the activity of every table, and the compact constellation. The server hands over what it read;
// the connection takes over from there. Every figure the page cannot know is shown as unknown, never as 0.
import Link from "next/link";
import { useEffect, useMemo, useRef } from "react";

import type { Supply } from "@swanomaly/sdk";
import { Amount, Badge, Button, EmptyState, Hash, LiveIndicator, StatTile } from "@swanomaly/ui/components";
import { NO_DATA } from "@swanomaly/ui/phase";

import { activeTables, drawnTables, equalWeights, familyOfTable, famClass, type RegistryTable } from "@/lib/activity";
import { figure } from "@/lib/format";
import type { NetworkHistory } from "@/lib/net-history";
import { networkOfAddress, type NetworkName } from "@/lib/net-name";
import { reducedMotion, useNow } from "@/lib/now";
import { attemptRate, formatRate, windowStats } from "@/lib/stats";
import { ago, clock } from "@/lib/time";

import { BlockStream, type TableName } from "./BlockStream";
import { ChainSeed, useChain, type ChainBlock } from "./ChainProvider";
import { MiniConstellation } from "./MiniConstellation";
import { NetAddresses } from "./net-addresses";
import { TableActivity } from "./TableActivity";
import { Tick } from "./Tick";
import { LoadError, useWaiting } from "@/components/Phase";

const LINK_LABEL = { live: "Live", polling: "Live, refreshed every 10 s", connecting: "Connecting", offline: "Offline: showing the last known state" } as const;

/** The gaps between mined blocks, oldest first. */
function gaps(blocks: ChainBlock[]): number[] {
  const mined = blocks.filter((b) => b.height > 0).sort((a, b) => a.height - b.height);
  return mined.slice(1).map((b, i) => b.timestamp - mined[i]!.timestamp);
}

/** The supply card: the cap the protocol fixes, what mining has created so far and what circulates, from the node's tip state. */
function SupplyCard({ supply }: { supply: Supply | null }) {
  const mined = supply && supply.mining_ceiling > 0 ? (supply.mined_supply / supply.mining_ceiling) * 100 : null;
  const circulating = supply && supply.max_supply > 0 ? (supply.circulating_supply / supply.max_supply) * 100 : null;
  return (
    <section className="card net-supply" aria-labelledby="supply-h">
      <div className="card-head">
        <div>
          <h2 id="supply-h" className="t-h2">
            Supply
          </h2>
          <p className="card-note">A hard cap fixed by the protocol. Every figure is read from the chain&apos;s tip state.</p>
        </div>
        <Link href="/supply" className="ex-link">
          Every supply figure
        </Link>
      </div>
      {supply === null ? (
        <p className="ex-unknown">The supply did not load. Nothing is shown rather than a guess.</p>
      ) : (
        <>
          <dl className="net-supply__figs">
            <div className="net-supply__fig">
              <dt>Maximum supply</dt>
              <dd>
                <Amount value={supply.max_supply} />
              </dd>
            </div>
            <div className="net-supply__fig">
              <dt>Mined so far</dt>
              <dd>
                <Amount value={supply.mined_supply} />
              </dd>
            </div>
            <div className="net-supply__fig">
              <dt>Circulating</dt>
              <dd>
                <Amount value={supply.circulating_supply} />
              </dd>
            </div>
          </dl>
          {mined !== null ? (
            <>
              <svg className="net-meter" viewBox="0 0 100 4" preserveAspectRatio="none" role="img" aria-label={`Mined so far is ${mined.toFixed(4)} percent of the mining ceiling`}>
                <rect className="net-meter__track" x="0" y="0" width="100" height="4" rx="2" />
                <rect className="net-meter__a" x="0" y="0" width={Math.max(0.8, Math.min(100, mined))} height="4" rx="2" />
              </svg>
              <p className="card-note">
                {mined < 0.01 ? "Under 0.01" : mined.toFixed(2)} % of the mining ceiling is mined{circulating !== null ? `; ${circulating < 0.01 ? "under 0.01" : circulating.toFixed(2)} % of the maximum supply circulates` : ""}.
              </p>
            </>
          ) : null}
        </>
      )}
    </section>
  );
}

export interface DashboardProps {
  initial: ChainBlock[] | null;
  tables: RegistryTable[] | null;
  /** The address history the API served with the page, or null (an older API, or none yet). */
  history: NetworkHistory | null;
  /** `addresses_seen` of /v1/network, used alone when the history is missing. */
  wallets: number | null;
  supply: Supply | null;
  /** The network the API serves, when the server could tell. */
  network: NetworkName | null;
  apiBase: string;
}

export function Dashboard({ initial, tables, history, wallets, supply, network, apiBase }: DashboardProps) {
  const waiting = useWaiting();
  const chain = useChain();
  const blocks = chain.blocks.length > 0 ? chain.blocks : (initial ?? []);
  const tip = blocks[0];
  const now = useNow(2000);
  const names = useMemo(() => new Map<number, TableName>((tables ?? []).map((t) => [t.table_id, { code: t.code, name: t.name }] as const)), [tables]);

  const stats = tip ? windowStats(blocks) : null;
  const rate = tip ? attemptRate([...blocks].sort((a, b) => a.height - b.height)) : null;
  const [rateValue, rateUnit] = tip && rate !== null ? formatRate(rate).split(" ") : [null, undefined];
  const blockGaps = useMemo(() => gaps(blocks).slice(-48), [blocks]);
  const shareTrend = useMemo(() => [...blocks].sort((a, b) => a.height - b.height).slice(-48).map((b) => b.share_count), [blocks]);
  const tableCount = tables ? activeTables(tables) : null;
  const link = chain.link;

  // The newest block lights a ring behind the height (a short pulse, never a loop).
  const ring = useRef<HTMLSpanElement>(null);
  const seen = useRef<number | null>(tip?.height ?? null);
  useEffect(() => {
    const h = tip?.height ?? null;
    const before = seen.current;
    seen.current = h;
    if (before === null || h === null || h <= before || reducedMotion()) return;
    ring.current?.animate([{ transform: "scale(0.55)", opacity: 0.75 }, { transform: "scale(1.5)", opacity: 0 }], { duration: 1500, easing: "cubic-bezier(0.2, 0.8, 0.2, 1)" });
  }, [tip?.height]);

  const net = network ?? networkOfAddress(tip?.miner);
  const family = tip ? familyOfTable(tip.table_id) : undefined;
  const tipTable = tip ? names.get(tip.table_id) : undefined;
  const liveState = link === "offline" ? "offline" : link === "connecting" && !tip ? "connecting" : "live";

  return (
    <>
      {initial && initial.length > 0 ? <ChainSeed blocks={initial} /> : null}
      <section className="ex-hero vignette" aria-labelledby="ov-title" data-link={link}>
        <div className="ex-hero__inner wrap">
          <div className="ex-hero__copy">
            <p className="t-eyebrow ex-eyebrow">
              Swanomaly explorer {net ? <Badge tone="neutral">{net.label}</Badge> : null}
            </p>
            <h1 id="ov-title" className="t-headline ex-h1">
              Chain overview
            </h1>
            <p className="t-lead ex-hero__lead">
              A useful proof-of-work chain: every block is won by running a scientific simulation, and every node re-checks it.
              {net?.id === "testnet" ? " You are looking at the testnet." : ""}
            </p>
            {tip ? (
              <div className="ex-tipcard">
                <div className="ex-tipcard__label">
                  <span className="t-h3">Chain height</span>
                  <LiveIndicator state={liveState} label={LINK_LABEL[link]} />
                </div>
                <div className="ex-tipcard__fig">
                  <span ref={ring} className="ex-pulse" aria-hidden="true" />
                  <Link href={`/block/${tip.height}`} className="ex-height" aria-label={`Latest block ${figure(tip.height)}`}>
                    <Tick value={tip.height} intro={false} />
                  </Link>
                </div>
                <p className="ex-tipcard__meta">
                  <span className={`fchip ${famClass(tip.table_id)}`}>
                    <code>{tipTable?.code ?? `#${tip.table_id}`}</code>
                    {tipTable ? <span>{tipTable.name}</span> : family ? <span>{family.name}</span> : null}
                  </span>
                  <span aria-hidden="true">·</span>
                  <time dateTime={new Date(tip.timestamp * 1000).toISOString()}>{now === null ? `${clock(tip.timestamp)} UTC` : ago(tip.timestamp, now)}</time>
                  <span aria-hidden="true">·</span>
                  <span>
                    {tip.tx_count} {tip.tx_count === 1 ? "transaction" : "transactions"}
                  </span>
                </p>
                <p className="ex-tipcard__hash">
                  <Hash value={tip.hash} kind="block" href={`/block/${tip.height}`} head={12} tail={8} />
                </p>
              </div>
            ) : (
              <div className="ex-tipcard ex-tipcard--unknown">
                <div className="ex-tipcard__label">
                  <span className="t-h3">Chain height</span>
                  <LiveIndicator state={!waiting && link === "offline" ? "offline" : "connecting"} label={waiting ? "Unavailable" : link === "offline" ? "Offline" : "Connecting"} />
                </div>
                <p className="ex-height ex-height--unknown">
                  <span aria-hidden="true">—</span>
                  <span className="sr-only">Unknown</span>
                </p>
                <p className="ex-tipcard__meta">{waiting ? NO_DATA.body : "The chain has not answered yet. Nothing is guessed: figures stay unknown until a block arrives."}</p>
              </div>
            )}
            <div className="ex-actions-row">
              {tip ? (
                <Link href={`/block/${tip.height}#proof`} className="swn-btn" data-variant="primary" data-size="lg">
                  <span className="swn-btn__label">Verify the latest block</span>
                </Link>
              ) : null}
              <Link href="/blocks" className="swn-btn" data-variant="secondary" data-size="lg">
                <span className="swn-btn__label">All blocks</span>
              </Link>
            </div>
          </div>
          <div className="ex-hero__stage">
            <MiniConstellation blocks={blocks} />
          </div>
        </div>
        <div className="ex-figures wrap">
          <StatTile
            size="lg"
            label="Block time"
            value={stats && stats.meanBlockSeconds !== null ? stats.meanBlockSeconds.toFixed(1) : null}
            unit="s average"
            trend={blockGaps.length > 1 ? blockGaps : undefined}
            trendLabel={`Seconds between blocks, last ${blockGaps.length} blocks`}
          />
          <StatTile size="lg" label="Hashrate (estimate)" value={rateValue ?? null} unit={rateUnit} />
          <StatTile
            size="lg"
            label="Active tables"
            value={tableCount === null ? null : <Tick value={tableCount} />}
            unit={tableCount === null ? undefined : tableCount === 1 ? "table in the registry" : "tables in the registry"}
          />
          <StatTile
            size="lg"
            label="Paid shares"
            value={stats ? <Tick value={stats.shares} /> : null}
            unit={stats ? `in ${figure(stats.blocks)} blocks` : undefined}
            trend={shareTrend.length > 1 ? shareTrend : undefined}
            trendLabel={`Shares paid per block, last ${shareTrend.length} blocks`}
          />
        </div>
      </section>

      <div className="ex-main ex-stack">
        <NetAddresses initial={history} fallbackTotal={wallets} apiBase={apiBase} network={net} variant="band" />
        {blocks.length === 0 ? (
          initial === null && link !== "connecting" ? (
            <LoadError
              title="The chain data did not answer"
              icon="alert"
              headingLevel={2}
              actions={
                <Button variant="secondary" onClick={() => window.location.reload()}>
                  Try again
                </Button>
              }
            >
              The explorer could not reach the public API. The page keeps trying in the background and fills in as soon as it answers.
            </LoadError>
          ) : (
            <EmptyState title="No block yet" icon="cube" headingLevel={2}>
              New blocks appear here as soon as the chain moves.
            </EmptyState>
          )
        ) : (
          <div className="ex-split">
            <section className="card ex-card-stream" aria-labelledby="stream-h">
              <div className="card-head">
                <div>
                  <h2 id="stream-h" className="t-h2">
                    Latest blocks
                  </h2>
                  <p className="card-note">Newest first. Select a block to see its proof.</p>
                </div>
                <Link href="/blocks" className="ex-link">
                  View all blocks
                </Link>
              </div>
              <BlockStream blocks={blocks} names={names} />
            </section>
            <section className="card ex-card-activity" aria-labelledby="act-h">
              <div className="card-head">
                <div>
                  <h2 id="act-h" className="t-h2">
                    Table activity
                  </h2>
                  <p className="card-note">{net?.id === "mainnet" && tables && drawnTables(tables).length === 7 && equalWeights(tables) ? "Seven launch tables, one in seven each: which one won each block." : "Which table won each block."}</p>
                </div>
                <Link href="/tables" className="ex-link">
                  All tables
                </Link>
              </div>
              {tables ? (
                <TableActivity tables={tables} blocks={blocks} />
              ) : (
                <EmptyState title="The table registry did not answer" icon="layers" headingLevel={3}>
                  Block counts per table need the registry. Try again in a moment.
                </EmptyState>
              )}
            </section>
          </div>
        )}

        <div className="ex-grid-2">
          <SupplyCard supply={supply} />
        <aside className="ex-verify card" aria-labelledby="verify-h">
          <div>
            <p className="t-eyebrow">Verify it yourself</p>
            <h2 id="verify-h" className="t-title">
              Do not take the explorer&apos;s word for it.
            </h2>
            <p className="t-lead">
              Every winning attempt is public. Open a block and this browser re-computes its hash, its proof of work, its paid shares and its reward split from the raw bytes, then shows you how to replay the attempt with the table&apos;s reference simulator.
            </p>
          </div>
          <div className="ex-actions-row">
            {tip ? (
              <Link href={`/block/${tip.height}#proof`} className="swn-btn" data-variant="primary" data-size="md">
                <span className="swn-btn__label">Verify block {figure(tip.height)}</span>
              </Link>
            ) : null}
            <Link href="/terminal" className="swn-btn" data-variant="secondary" data-size="md">
              <span className="swn-btn__label">Open the terminal</span>
            </Link>
          </div>
        </aside>
        </div>
      </div>
    </>
  );
}
