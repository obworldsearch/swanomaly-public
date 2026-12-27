"use client";
// The distinct addresses the chain has shown, as a showpiece that stays truthful: a large counting figure, what the last day
// and the last 720 blocks added, the split by role, the living field of addresses (net-field.tsx) and, on the Network page,
// the growth curve and the latest first sightings. The server hands over what it read; the page then asks the API again
// when a new block arrives. The words never say "users" or "holders": an address is a payout or account string that a block
// or a transaction named, and one person can use several.
import Link from "next/link";
import { useCallback, useEffect, useId, useRef, useState } from "react";

import { Badge, EmptyState, Hash } from "@swanomaly/ui/components";

import { figure } from "@/lib/format";
import { ROLE_KEYS, ROLE_TEXT, ofTotal, type NetworkHistory } from "@/lib/net-history";
import type { NetworkName } from "@/lib/net-name";

import { useChain } from "./ChainProvider";
import { Chart } from "./Chart";
import { NetField } from "./net-field";
import { RelTime } from "./RelTime";
import { Tick } from "./Tick";
import { LoadError } from "@/components/Phase";

/** The history, kept current: asked again when a block arrives, every 30 s otherwise, every 4 s while the first count is unfinished. */
function useHistory(initial: NetworkHistory | null, apiBase: string): NetworkHistory | null {
  const [h, setH] = useState<NetworkHistory | null>(initial);
  const current = useRef(h);
  current.current = h;
  const { tip } = useChain();
  const lastTip = useRef(initial?.tip ?? -1);

  const load = useCallback(async (signal: AbortSignal) => {
    try {
      const r = await fetch(`${apiBase.replace(/\/+$/, "")}/v1/network/history?points=120`, { signal, headers: { accept: "application/json" } });
      if (!r.ok) return;
      const next = (await r.json()) as NetworkHistory;
      const cur = current.current;
      if (!cur || next.tip !== cur.tip || next.height !== cur.height || next.total !== cur.total || next.complete !== cur.complete) {
        lastTip.current = Math.max(lastTip.current, next.tip);
        setH(next);
      }
    } catch {
      // keeps the last good figures
    }
  }, [apiBase]);

  useEffect(() => {
    let off = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const ctl = new AbortController();
    const loop = async () => {
      await load(ctl.signal);
      if (off) return;
      const cur = current.current;
      timer = setTimeout(loop, cur === null ? 60_000 : cur.complete ? 30_000 : 4_000);
    };
    // The server already read it: the first ask waits.
    timer = setTimeout(loop, current.current === null ? 1_500 : 12_000);
    return () => {
      off = true;
      ctl.abort();
      if (timer) clearTimeout(timer);
    };
  }, [load]);

  useEffect(() => {
    if (tip === null || tip <= lastTip.current) return;
    const ctl = new AbortController();
    const t = setTimeout(() => void load(ctl.signal), 1_200);
    return () => {
      clearTimeout(t);
      ctl.abort();
    };
  }, [tip, load]);

  return h;
}

const PLURAL = (n: number, one: string, many: string) => (n === 1 ? one : many);

function Delta({ label, value, note, hint }: { label: string; value: string; note?: string; hint?: string }) {
  return (
    <div className="net-delta">
      <dt className="net-delta__label">{label}</dt>
      <dd className="net-delta__value">
        <span className="t-num">{value}</span>
        {note ? <span className="net-delta__note">{note}</span> : null}
      </dd>
      {hint ? <dd className="net-delta__hint">{hint}</dd> : null}
    </div>
  );
}

function Deltas({ h }: { h: NetworkHistory }) {
  const dayAll = h.last_day.blocks >= h.height + 1;
  const winAll = h.last_window.blocks >= h.height + 1;
  const newest = h.latest[0];
  return (
    <dl className="net-deltas">
      <Delta
        label="New in the last 24 h"
        value={`+${figure(h.last_day.new)}`}
        hint={dayAll ? "The chain is younger than a day: this is everything so far." : `Over ${figure(h.last_day.blocks)} blocks.`}
      />
      <Delta
        label={`New in the last ${figure(h.last_window.blocks)} ${PLURAL(h.last_window.blocks, "block", "blocks")}`}
        value={`+${figure(h.last_window.new)}`}
        hint={winAll ? "Fewer blocks than a window yet: this is everything so far." : "A window is 720 blocks."}
      />
      {newest ? (
        <div className="net-delta">
          <dt className="net-delta__label">Newest address</dt>
          <dd className="net-delta__value">
            <Link href={`/block/${newest.height}`} className="ex-tlink t-num">
              block {figure(newest.height)}
            </Link>
          </dd>
          <dd className="net-delta__hint">
            <RelTime timestamp={newest.timestamp} />
          </dd>
        </div>
      ) : null}
    </dl>
  );
}

function Roles({ h }: { h: NetworkHistory }) {
  return (
    <section className="card net-roles" aria-label="Addresses by role">
      <ul role="list">
        {ROLE_KEYS.map((k, i) => {
          const n = h.roles[k];
          const pct = h.total > 0 ? Math.max(n > 0 ? 1.5 : 0, Math.min(100, (n / h.total) * 100)) : 0;
          return (
            <li key={k} className={`net-role net-role-${i}`}>
              <div className="net-role__head">
                <span className="net-role__label">{ROLE_TEXT[k].label}</span>
                <span className="net-role__n t-num">
                  {figure(n)} <span className="net-role__pct">{ofTotal(n, h.total)}</span>
                </span>
              </div>
              <svg className="net-role__bar" viewBox="0 0 100 6" preserveAspectRatio="none" aria-hidden="true">
                <rect className="net-role__track" x="0" y="0" width="100" height="6" rx="3" />
                {n > 0 ? <rect className="net-role__fill" x="0" y="0" width={pct} height="6" rx="3" /> : null}
              </svg>
              <p className="net-role__what">{ROLE_TEXT[k].what}</p>
            </li>
          );
        })}
      </ul>
      <p className="card-note">Roles overlap: an address that won a block and held a share is counted in both. The total above counts each address once.</p>
    </section>
  );
}

const ROLE_CHIP: Record<string, string> = { miner: "Block winner", share_holder: "Share holder", sender: "Sender", recipient: "Recipient" };
const ROLE_INDEX: Record<string, number> = { miner: 0, share_holder: 1, sender: 2, recipient: 3 };

function Latest({ h }: { h: NetworkHistory }) {
  if (h.latest.length === 0) return null;
  return (
    <section className="card net-latest" aria-labelledby="net-latest-h">
      <div className="card-head">
        <div>
          <h3 id="net-latest-h" className="t-h2">
            Latest addresses seen for the first time
          </h3>
          <p className="card-note">Each one was named by the block shown, in the role shown. Select an address to open its page.</p>
        </div>
      </div>
      <ol className="net-latest__list" role="list">
        {h.latest.map((s) => (
          <li key={`${s.address}`} className={`net-latest__row net-role-${ROLE_INDEX[s.role] ?? 0}`}>
            <span className="net-latest__role">
              <span className="net-legend__dot" aria-hidden="true" />
              {ROLE_CHIP[s.role] ?? s.role}
            </span>
            <Hash value={s.address} kind="address" href={`/address/${s.address}`} head={14} tail={8} />
            <Link href={`/block/${s.height}`} className="ex-tlink t-num">
              block {figure(s.height)}
            </Link>
            <RelTime timestamp={s.timestamp} />
          </li>
        ))}
      </ol>
    </section>
  );
}

function Growth({ h }: { h: NetworkHistory }) {
  if (h.points.length < 2) {
    return (
      <p className="ex-unknown">
        The growth curve appears once two or more blocks have revealed addresses.
      </p>
    );
  }
  const fmt = (x: number) => `block ${figure(x)}`;
  return (
    <div className="net-growth">
      <article className="card">
        <div className="card-head">
          <div>
            <h3 className="t-h2">Distinct addresses over time</h3>
            <p className="card-note">Running total at the end of each group of {figure(h.blocks_per_point)} {PLURAL(h.blocks_per_point, "block", "blocks")}.</p>
          </div>
        </div>
        <Chart kind="line" tone={1} fromZero points={h.points.map((p) => ({ x: p.height, y: p.total }))} label="Distinct addresses seen on chain, running total by block" xName="Block" yName="Addresses" formatX={fmt} formatY={figure} />
      </article>
      <article className="card">
        <div className="card-head">
          <div>
            <h3 className="t-h2">New addresses per group of blocks</h3>
            <p className="card-note">Addresses first seen in each group of {figure(h.blocks_per_point)} {PLURAL(h.blocks_per_point, "block", "blocks")}.</p>
          </div>
        </div>
        <Chart kind="bars" tone={2} points={h.points.map((p) => ({ x: p.height, y: p.new }))} label="New distinct addresses per group of blocks" xName="Block" yName="New addresses" formatX={fmt} formatY={figure} />
      </article>
    </div>
  );
}

export interface NetAddressesProps {
  initial: NetworkHistory | null;
  /** `addresses_seen` of /v1/network, shown on its own when the history is not available. */
  fallbackTotal: number | null;
  apiBase: string;
  network: NetworkName | null;
  /** band: the overview's card. page: the Network page's hero, roles, growth and latest addresses. */
  variant: "band" | "page";
}

export function NetAddresses({ initial, fallbackTotal, apiBase, network, variant }: NetAddressesProps) {
  const h = useHistory(initial, apiBase);
  const title = useId();
  const page = variant === "page";
  const total = h ? h.total : fallbackTotal;

  if (total === null) {
    return (
      <section className="net-hero" aria-labelledby={title} data-variant={variant}>
        <h2 id={title} className="t-h3">
          Distinct addresses seen on chain
        </h2>
        <LoadError title="The address count did not load" headingLevel={3}>
          The explorer could not reach the public API. Nothing is shown rather than a guess. Reload the page to try again.
        </LoadError>
      </section>
    );
  }

  const net = network ? <Badge tone="neutral">{network.label}</Badge> : null;
  return (
    <>
      <section className="net-hero" aria-labelledby={title} data-variant={variant}>
        <div className="net-hero__grid">
          <div className="net-hero__copy">
            <div className="net-hero__eyebrow">
              <h2 id={title} className="t-h3">
                Distinct addresses seen on chain
              </h2>
              {net}
            </div>
            <p className={typeof total === "number" ? "net-count" : "net-count net-count--unknown"} aria-live="off">
              <Tick value={total} />
            </p>
            <p className="net-count__label">
              {total === 0
                ? "No address has acted on chain yet. The first block winner or sender appears here."
                : h
                  ? `Counted through block ${figure(h.height)}${network?.id === "testnet" ? ", on the testnet" : ""}. An address counts from the first time a block or a transaction names it.`
                  : "From the chain's own records. An address counts from the first time a block or a transaction names it."}
            </p>
            {h && !h.complete ? (
              <p className="net-catchup" role="status">
                Counting the chain&apos;s history: through block {figure(h.height)} of {figure(h.tip)}. The figures are exact up to that block and keep growing as the count catches up.
              </p>
            ) : null}
            {h ? <Deltas h={h} /> : <p className="ex-unknown">The growth over time is not available from this API yet.</p>}
            {!page ? (
              <div className="ex-actions-row">
                <Link href="/network" className="swn-btn" data-variant="secondary" data-size="md">
                  <span className="swn-btn__label">Explore the network</span>
                </Link>
                <Link href="/miners" className="swn-btn" data-variant="ghost" data-size="md">
                  <span className="swn-btn__label">Who won the blocks</span>
                </Link>
              </div>
            ) : null}
          </div>
          <div className="net-hero__stage">
            {h && h.points.length > 0 ? (
              <NetField series={h.points} blocksPerPoint={h.blocks_per_point} compact={!page} />
            ) : (
              <EmptyState title={total === 0 ? "No address yet" : "The field needs the growth history"} icon="activity" headingLevel={3}>
                {total === 0 ? "Each address appears as a point the first time a block names it." : "The count above is current. The picture of how it grew appears when the API serves the history."}
              </EmptyState>
            )}
          </div>
        </div>
        <p className="net-honest">
          An address is a payout or account string that a block or a transaction named. One person can use several, and an address that has never acted is not seen: this is not a count of users or of holders of funds.
        </p>
      </section>
      {page && h ? (
        <>
          <Roles h={h} />
          <Growth h={h} />
          <Latest h={h} />
        </>
      ) : null}
    </>
  );
}
