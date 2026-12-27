"use client";
// Activity: every payment of the wallet's two addresses, pending ones first, and the detail of one payment.
import { useEffect, useMemo, useState } from "react";

import { memoText, utc } from "@swanomaly/ui";
import { Amount, Banner, Button, EmptyState, ErrorState, Hash, Icon, ProofStatus, Segmented, Skeleton, SkeletonGroup } from "@swanomaly/ui/components";
import { type Direction, SLOW_AFTER_MS, confirmationsOf, describeTx, stillPending } from "@swanomaly/wallet";

import { type BlockInfo, blockAt } from "../lib/api.ts";
import { friendly, useChain } from "../lib/chain.tsx";
import { useOutbox } from "../lib/outbox.ts";
import { hrefOf } from "../lib/route.ts";
import { useNewIds } from "../lib/watch.ts";
import { Card, Fact, PageTitle, StatusMark, Timeline, shortAddress } from "./bits.tsx";
import type { Session } from "./Wallet.tsx";

/** One line of the activity list: a payment on the chain or one that is pending. */
export interface Row {
  id: string;
  direction: Direction;
  title: string;
  counterparty: string | null;
  amount: number | null;
  /** Signed from the wallet's point of view; 0 for a move between its own addresses. */
  delta: number | null;
  fee: number;
  sender: string;
  recipient: string | null;
  memo: string | null;
  height: number | null;
  confirmations: number | null;
  pending: boolean;
  /** Milliseconds since the payment was sent from this tab (pending only). */
  sentAt: number | null;
}

/** The wallet's rows: pending payments first, then the chain, newest first. `null` while the history is being read. */
export function useRows(session: Session): Row[] | null {
  const chain = useChain();
  const sent = useOutbox();
  return useMemo(() => {
    if (chain.txs === null) return null;
    const own = new Set([session.accounts.hybrid.address, session.accounts.classical.address]);
    const pending: Row[] = stillPending(sent, chain.txs).map((e) => {
      const moved = own.has(e.to);
      return { id: e.id, direction: moved ? "moved" : "sent", title: moved ? "Moved between your addresses" : "Sent", counterparty: e.to, amount: e.amount, delta: moved ? 0 : -e.amount, fee: e.fee, sender: e.from, recipient: e.to, memo: null, height: null, confirmations: null, pending: true, sentAt: e.at };
    });
    const confirmed: Row[] = chain.txs.map((t) => {
      const v = describeTx(t, own);
      return { id: t.id, direction: v.direction, title: v.title, counterparty: v.counterparty, amount: t.amount, delta: v.delta, fee: t.fee, sender: t.sender, recipient: t.recipient, memo: memoText(t.memo), height: t.height, confirmations: confirmationsOf(chain.tip, t.height), pending: false, sentAt: null };
    });
    return [...pending, ...confirmed];
  }, [chain.txs, chain.tip, sent, session.accounts]);
}

const DIR_ICON = { sent: "arrow-up", received: "arrow-down", moved: "refresh", other: "layers" } as const;

function AmountOf({ row, size = "md" }: { row: Row; size?: "md" | "lg" }) {
  if (row.amount === null) return <Amount value={null} />;
  if (row.direction === "moved" || row.direction === "other") return <Amount value={row.amount} size={size} />;
  return <Amount value={row.delta} delta signDisplay="always" size={size} />;
}

export function ActivityRow({ row, fresh = false }: { row: Row; fresh?: boolean }) {
  const who = row.counterparty ? `${row.direction === "received" ? "from" : "to"} ${shortAddress(row.counterparty)}` : "";
  return (
    <li>
      <a className="w-row" href={hrefOf("activity", row.id)} data-pending={row.pending || undefined} data-fresh={fresh || undefined} data-testid="activity-row">
        <span className="w-row__icon" data-dir={row.direction} aria-hidden="true">
          <Icon name={DIR_ICON[row.direction]} size={20} />
        </span>
        <span className="w-row__main">
          <span className="w-row__title">{row.title}</span>
          <span className="w-row__sub">{who}</span>
        </span>
        <span className="w-row__end">
          <AmountOf row={row} />
          {row.pending ? (
            <ProofStatus status="pending" size="sm" />
          ) : (
            <span className="w-row__meta">{row.confirmations === null ? `Block ${row.height?.toLocaleString("en-US")}` : `${row.confirmations.toLocaleString("en-US")} confirmation${row.confirmations === 1 ? "" : "s"}`}</span>
          )}
        </span>
      </a>
    </li>
  );
}

export function ActivitySkeleton({ rows = 3 }: { rows?: number }) {
  return (
    <SkeletonGroup label="Loading activity" className="w-skel-rows">
      {Array.from({ length: rows }, (_, i) => (
        <div key={i} className="w-skel-row">
          <Skeleton shape="circle" width="2.5rem" />
          <div className="w-skel-row__text">
            <Skeleton width="40%" />
            <Skeleton width="62%" />
          </div>
          <Skeleton width="5rem" />
        </div>
      ))}
    </SkeletonGroup>
  );
}

export function ActivityEmpty({ go, level = 3 }: { go?: () => void; level?: 2 | 3 }) {
  return (
    <EmptyState
      headingLevel={level}
      icon="inbox"
      title="No payments yet"
      actions={
        go ? (
          <Button variant="secondary" iconStart="receive" onClick={go}>
            Receive SWNM
          </Button>
        ) : undefined
      }
    >
      Payments you send and receive appear here, each with its own status. Share your address from Receive to get paid.
    </EmptyState>
  );
}

/* ---------- List ---------- */

export function Activity({ session }: { session: Session }) {
  const rows = useRows(session);
  const chain = useChain();
  const [filter, setFilter] = useState("all");
  const shown = rows?.filter((r) => filter === "all" || r.direction === filter) ?? null;
  const fresh = useNewIds(rows?.map((r) => r.id) ?? null);
  const waiting = shown?.filter((r) => r.pending) ?? [];
  const settled = shown?.filter((r) => !r.pending) ?? [];
  return (
    <>
      <PageTitle lead="Every payment of your hybrid and classical addresses, newest first. Each one is pending until a block includes it.">Activity</PageTitle>
      <Card
        aside={
          <Segmented
            label="Show"
            size="sm"
            value={filter}
            onChange={setFilter}
            options={[
              { value: "all", label: "All" },
              { value: "sent", label: "Sent" },
              { value: "received", label: "Received" },
            ]}
          />
        }
      >
        {shown === null ? (
          chain.error && chain.hybridTxs === null ? (
            <ErrorState headingLevel={2} title="Activity could not be loaded" actions={<Button onClick={chain.refresh}>Try again</Button>}>
              {friendly(chain.error)} Check your connection and try again. Your funds are not affected.
            </ErrorState>
          ) : (
            <ActivitySkeleton rows={5} />
          )
        ) : shown.length === 0 ? (
          rows && rows.length > 0 ? (
            <EmptyState headingLevel={2} icon="filter" title="Nothing matches this filter">Show all activity to see every payment.</EmptyState>
          ) : (
            <ActivityEmpty level={2} go={() => (window.location.hash = hrefOf("receive"))} />
          )
        ) : (
          <>
            {waiting.length > 0 ? (
              <section className="w-group" aria-labelledby="w-pending-h">
                <h2 className="w-group__title" id="w-pending-h">
                  Waiting for a block <span className="w-group__n">{waiting.length}</span>
                </h2>
                <ul className="w-rows" aria-label="Pending payments">
                  {waiting.map((r) => (
                    <ActivityRow key={r.id} row={r} fresh={fresh.has(r.id)} />
                  ))}
                </ul>
              </section>
            ) : null}
            {settled.length > 0 ? (
              <section className="w-group" aria-labelledby="w-done-h">
                <h2 className="w-group__title" id="w-done-h">
                  Confirmed <span className="w-group__n">{settled.length}</span>
                </h2>
                <ul className="w-rows" aria-label="Confirmed payments">
                  {settled.map((r) => (
                    <ActivityRow key={r.id} row={r} fresh={fresh.has(r.id)} />
                  ))}
                </ul>
              </section>
            ) : null}
          </>
        )}
      </Card>
      <MiningRewards />
    </>
  );
}

/** Rewards the two addresses mined. They are not payments, so the list above does not have them. */
function MiningRewards() {
  const { earnings } = useChain();
  if (!earnings || earnings.length === 0) return null;
  return (
    <Card title="Mining rewards">
      <p className="w-muted">Blocks you won and shares paid to you, newest first. A reward becomes spendable 720 blocks after its block, about a day.</p>
      <ul className="w-rows" aria-label="Mining rewards">
        {earnings.slice(0, 20).map((e) => (
          <li key={`${e.kind}-${e.height}-${e.reference}`}>
            <div className="w-row" data-testid="reward-row">
              <span className="w-row__icon" data-dir="received" aria-hidden="true">
                <Icon name="arrow-down" size={20} />
              </span>
              <span className="w-row__main">
                <span className="w-row__title">{e.kind === "block" ? "Block won" : "Shares paid"}</span>
                <span className="w-row__sub">
                  Block {e.height.toLocaleString("en-US")}
                  {e.kind === "share" ? ` · ${e.reference}` : ""}
                </span>
              </span>
              <span className="w-row__end">
                <Amount value={Number(e.amount)} delta signDisplay="always" />
                <span className="w-row__meta">{utc(e.timestamp)}</span>
              </span>
            </div>
          </li>
        ))}
      </ul>
      {earnings.length > 20 ? <p className="w-muted">The 20 latest of {earnings.length.toLocaleString("en-US")} read. The explorer lists your address too.</p> : null}
    </Card>
  );
}

/* ---------- Detail ---------- */

export function ActivityDetail({ session, id }: { session: Session; id: string }) {
  const rows = useRows(session);
  const chain = useChain();
  const row = rows?.find((r) => r.id === id) ?? null;
  const [block, setBlock] = useState<BlockInfo | null>(null);
  const height = row?.height ?? null;
  useEffect(() => {
    if (height === null) return;
    let live = true;
    blockAt(height)
      .then((b) => live && setBlock(b))
      .catch(() => {});
    return () => {
      live = false;
    };
  }, [height]);
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    if (!row?.pending) return;
    const t = window.setInterval(() => setNow(Date.now()), 5_000);
    return () => window.clearInterval(t);
  }, [row?.pending]);

  const back = (
    <a className="w-back" href={hrefOf("activity")}>
      <Icon name="arrow-left" size={16} /> Activity
    </a>
  );
  if (rows === null)
    return (
      <>
        {back}
        <Card>
          <ActivitySkeleton rows={4} />
        </Card>
      </>
    );
  if (!row)
    return (
      <>
        {back}
        <ErrorState headingLevel={2} title="This payment is not in your activity" actions={<Button onClick={chain.refresh}>Check again</Button>}>
          It may still be on its way, or it belongs to another wallet. Check again in a few seconds.
        </ErrorState>
      </>
    );
  const slow = row.pending && row.sentAt !== null && now - row.sentAt > SLOW_AFTER_MS;
  const stamp = block ? `${new Date(block.timestamp * 1000).toISOString().replace("T", " ").replace(/\.\d+Z$/, "")} UTC` : null;
  const explorer = session.explorer;
  return (
    <>
      {back}
      <PageTitle>{row.title}</PageTitle>
      <Card className="w-detail">
        <div className="w-detail__top">
          <StatusMark state={row.pending ? "pending" : "confirmed"} />
          <div className="w-detail__amount">
            <AmountOf row={row} size="lg" />
          </div>
          {row.pending ? (
            <ProofStatus status={slow ? "stale" : "pending"} label={slow ? "Taking longer than usual" : "Pending"} />
          ) : (
            <ProofStatus status="verified" label={row.confirmations === null ? "Confirmed" : `Confirmed · ${row.confirmations.toLocaleString("en-US")} confirmation${row.confirmations === 1 ? "" : "s"}`} />
          )}
          {slow ? <p className="w-muted">The network accepted this payment and it is waiting for a block. Nothing is lost: it confirms when a block includes it. You do not need to send it again.</p> : null}
        </div>
        <Timeline
          label="Progress of this payment"
          items={
            row.direction === "received"
              ? [
                  { label: "Sent by the other wallet", state: "done" },
                  { label: row.pending ? "Waiting for a block" : "Included in a block", detail: row.height !== null ? `Block ${row.height.toLocaleString("en-US")}` : undefined, state: row.pending ? "current" : "done" },
                ]
              : [
                  { label: "Signed on this device", detail: "Your keys never left it", state: "done" },
                  { label: "Accepted by the network", state: "done" },
                  { label: row.pending ? "Waiting for a block" : "Included in a block", detail: row.height !== null ? `Block ${row.height.toLocaleString("en-US")}` : undefined, state: row.pending ? "current" : "done" },
                ]
          }
        />
        <dl className="w-facts">
          <Fact label="From">
            <Hash value={row.sender} kind="address" head={12} tail={8} />
          </Fact>
          {row.recipient ? (
            <Fact label="To">
              <Hash value={row.recipient} kind="address" head={12} tail={8} />
            </Fact>
          ) : null}
          {row.amount !== null ? <Fact label="Amount"><Amount value={row.amount} /></Fact> : null}
          <Fact label="Network fee">{row.direction === "received" ? <span className="w-muted">Paid by the sender</span> : <Amount value={row.fee} />}</Fact>
          <Fact label="Block">{row.height === null ? <span className="w-muted">Not in a block yet</span> : <span className="w-num">{row.height.toLocaleString("en-US")}</span>}</Fact>
          {stamp ? <Fact label="Included">{stamp}</Fact> : null}
          {row.memo ? <Fact label="Note (public)">{row.memo}</Fact> : null}
          <Fact label="Transaction ID">
            <Hash value={row.id} kind="transaction" full />
          </Fact>
        </dl>
        {explorer ? (
          <div className="w-actions">
            <a className="swn-btn" data-variant="secondary" data-size="md" href={`${explorer}/tx/${row.id}`} target="_blank" rel="noreferrer">
              <Icon name="external-link" size={16} />
              <span className="swn-btn__label">View in the explorer</span>
            </a>
          </div>
        ) : null}
      </Card>
      {row.pending ? <Banner tone="info" title="Waiting for a block">A block comes about every two minutes. A payment counts once a block includes it, and each later block makes it harder to undo. This page updates by itself.</Banner> : null}
    </>
  );
}
