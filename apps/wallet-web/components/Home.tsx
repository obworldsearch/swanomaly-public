"use client";
// Home: the balance first, what to do next (receive, send), the classical balance when there is one, and recent activity.
import { ago, swnm } from "@swanomaly/ui";
import { Button, ErrorState, LiveIndicator } from "@swanomaly/ui/components";

import { classicalUsed, useChain } from "../lib/chain.tsx";
import { type View, hrefOf } from "../lib/route.ts";
import { ActivityEmpty, ActivityRow, ActivitySkeleton, useRows } from "./Activity.tsx";
import { AddressBlock, BalanceFigure, Card, CopyButton, PageTitle } from "./bits.tsx";
import type { Session } from "./Wallet.tsx";

export function Home({ session, go }: { session: Session; go: (v: View) => void }) {
  const chain = useChain();
  const rows = useRows(session);
  const { hybrid, classical, error } = chain;
  const live = error ? "offline" : hybrid ? "live" : "connecting";
  return (
    <>
      <PageTitle hidden focus={false}>
        Home
      </PageTitle>
      <section className="w-hero" aria-label="Balance" data-live={live === "live" || undefined}>
        <div className="w-hero__top">
          <span className="w-eyebrow">Balance</span>
          <LiveIndicator state={live} label={error ? (chain.updatedAt ? `Offline · read ${ago(chain.updatedAt / 1000)}` : "Offline") : hybrid ? (chain.tip !== null ? `Live · block ${chain.tip.toLocaleString("en-US")}` : "Live") : "Reading the chain"} />
        </div>
        <BalanceFigure cygnets={hybrid?.balance ?? null} id={session.address} label="Balance" />
        {hybrid && hybrid.spendable !== hybrid.balance ? <p className="w-hero__sub">Spendable now: {swnm(hybrid.spendable)}</p> : null}
        {!hybrid && error ? (
          <p className="w-hero__sub" data-testid="balance-unknown">
            Your balance could not be read, so it is not shown. It is not zero: it is unknown.
          </p>
        ) : null}
        {!hybrid && !error ? <p className="w-hero__sub">Reading your balance from the network…</p> : null}
        {classicalUsed(classical) && classical ? (
          <p className="w-hero__note" data-testid="classical-balance">
            Also on your classical address: <strong>{swnm(classical.balance)}</strong>
            {classical.spendable !== classical.balance ? ` (spendable now: ${swnm(classical.spendable)})` : ""}.{" "}
            <a href={hrefOf("settings")} className="w-link">
              Move it or keep using it
            </a>
          </p>
        ) : null}
        <div className="w-hero__actions">
          <Button variant="primary" size="lg" iconStart="send" onClick={() => go("send")}>
            Send
          </Button>
          <Button variant="secondary" size="lg" iconStart="receive" onClick={() => go("receive")}>
            Receive
          </Button>
        </div>
      </section>

      <div className="w-split">
        <Card
          title="Recent activity"
          aside={
            rows && rows.length > 0 ? (
              <a href={hrefOf("activity")} className="w-link">
                See all
              </a>
            ) : undefined
          }
        >
          {rows === null ? (
            error ? (
              <ErrorState title="Activity could not be loaded" actions={<Button onClick={chain.refresh}>Try again</Button>}>
                Check your connection and try again. Your funds are not affected.
              </ErrorState>
            ) : (
              <ActivitySkeleton />
            )
          ) : rows.length === 0 ? (
            <ActivityEmpty go={() => go("receive")} />
          ) : (
            <ul className="w-rows" aria-label="Recent payments">
              {rows.slice(0, 4).map((r) => (
                <ActivityRow key={r.id} row={r} />
              ))}
            </ul>
          )}
        </Card>
        <Card title="Your address">
          <p className="w-muted">Hybrid and quantum-resistant: the address to share to get paid.</p>
          <AddressBlock address={session.address} />
          <CopyButton text={session.address} label="Copy address" />
        </Card>
      </div>
    </>
  );
}
