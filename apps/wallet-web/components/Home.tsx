"use client";
// Home: the balance first, calm and alive (a ring that turns slowly while the wallet is live, a mark when something arrives),
// what to do next, both accounts, the balance trail drawn from the real history, recent activity and a plain note on the chain.
import { ago, swnm } from "@swanomaly/ui";
import { Button, ErrorState, LiveIndicator } from "@swanomaly/ui/components";
import { Trail, balanceTrail } from "@swanomaly/ui/wallet";
import { LOCKED_NOTE } from "@swanomaly/wallet";

import { useActive } from "../lib/active.tsx";
import { classicalUsed, useChain } from "../lib/chain.tsx";
import { networkNote } from "../lib/network.ts";
import { type View, hrefOf } from "../lib/route.ts";
import { useReceived } from "../lib/watch.ts";
import { AccountRow } from "./Accounts.tsx";
import { ActivityEmpty, ActivityRow, ActivitySkeleton, useRows } from "./Activity.tsx";
import { BalanceFigure, Card, CopyButton, KIND_SHORT, PageTitle, shortAddress } from "./bits.tsx";
import type { Session } from "./Wallet.tsx";

export function Home({ session, go }: { session: Session; go: (v: View) => void }) {
  const chain = useChain();
  const rows = useRows(session);
  const { kind, set } = useActive();
  const { hybrid, classical, error } = chain;
  const acct = kind === "hybrid" ? hybrid : classical;
  const address = session.accounts[kind].address;
  const txs = kind === "hybrid" ? chain.hybridTxs : chain.classicalTxs;
  const live = error ? "offline" : hybrid ? "live" : "connecting";
  const received = useReceived(acct?.balance ?? null, address);
  // The trail is rebuilt from payments only: with mining rewards in the balance it would draw values that never were.
  const mined = chain.earnings === null || chain.earnings.length > 0 || (acct !== null && acct.spendable !== acct.balance);
  const trail = acct && txs && !mined ? balanceTrail(acct.balance, txs, address) : null;
  const note = networkNote(session.network);
  const empty = rows !== null && rows.length === 0 && acct !== null && acct.balance === 0;

  return (
    <>
      <PageTitle hidden focus={false}>
        Home
      </PageTitle>
      <section className="w-hero" aria-label="Balance" data-live={live === "live" || undefined} data-trail={trail ? "" : undefined} data-testid="hero">
        <svg className="w-hero__orbit" viewBox="0 0 320 320" aria-hidden="true" focusable="false" fill="none">
          <circle cx="160" cy="160" r="150" strokeWidth="1" strokeDasharray="3 9" />
          <circle cx="160" cy="160" r="112" strokeWidth="1" />
          <circle cx="160" cy="160" r="74" strokeWidth="1" strokeDasharray="1 6" />
          <circle className="w-hero__sat" cx="160" cy="10" r="4" />
        </svg>
        <div className="w-hero__top">
          <span className="w-eyebrow">{kind === "hybrid" ? "Balance" : "Classical balance"}</span>
          <LiveIndicator state={live} label={error ? (chain.updatedAt ? `Offline · read ${ago(chain.updatedAt / 1000)}` : "Offline") : hybrid ? (chain.tip !== null ? `Live · block ${chain.tip.toLocaleString("en-US")}` : "Live") : "Reading the chain"} />
        </div>
        <BalanceFigure cygnets={acct?.balance ?? null} id={address} label="Balance" />
        <div className="w-hero__line">
          {received !== null ? (
            <p className="w-arrived" role="status" data-testid="arrived">
              <span aria-hidden="true" className="w-arrived__pulse" />+{swnm(received)} just arrived
            </p>
          ) : null}
          {acct && acct.spendable !== acct.balance ? (
            <p className="w-hero__sub" data-testid="spendable">
              Spendable now: {swnm(acct.spendable)}. {LOCKED_NOTE}
            </p>
          ) : null}
          {!acct && error ? (
            <p className="w-hero__sub" data-testid="balance-unknown">
              Your balance could not be read, so it is not shown. It is not zero: it is unknown.
            </p>
          ) : null}
          {!acct && !error ? <p className="w-hero__sub">Reading your balance from the network…</p> : null}
          <p className="w-hero__acct">
            <span>{KIND_SHORT[kind]} account</span>
            <code>{shortAddress(address)}</code>
          </p>
        </div>
        {trail ? (
          <div className="w-hero__trail">
            <Trail values={trail} live={live === "live"} label={`Your ${KIND_SHORT[kind].toLowerCase()} balance after each of your last ${trail.length - 1} payment${trail.length === 2 ? "" : "s"}, from ${swnm(trail[0]!)} to ${swnm(trail[trail.length - 1]!)}`} />
            <span className="w-hero__trail-cap">Last {trail.length - 1} payment{trail.length === 2 ? "" : "s"}</span>
          </div>
        ) : null}
        {kind === "hybrid" && classicalUsed(classical) && classical ? (
          <p className="w-hero__note" data-testid="classical-balance">
            Also on your classical address: <strong>{swnm(classical.balance)}</strong>
            {classical.spendable !== classical.balance ? ` (spendable now: ${swnm(classical.spendable)})` : ""}.{" "}
            <button type="button" className="w-link" onClick={() => set("classical")}>
              View it
            </button>
            {" · "}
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
          <CopyButton text={address} label="Copy address" variant="ghost" size="lg" />
        </div>
      </section>

      {empty ? (
        <Card className="w-first" tone="positive">
          <div>
            <h2 className="w-card__title">Your wallet is ready</h2>
            <p className="w-muted">Nothing has arrived yet. Share your address to receive your first SWNM; this screen updates by itself when it lands.</p>
          </div>
          <Button variant="primary" iconStart="receive" onClick={() => go("receive")}>
            Show my address
          </Button>
        </Card>
      ) : null}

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
        <div className="w-side">
          <Card title="Your accounts">
            <div className="w-accounts">
              <AccountRow session={session} kind="hybrid" selected={kind === "hybrid"} onSelect={() => set("hybrid")} />
              <AccountRow session={session} kind="classical" selected={kind === "classical"} onSelect={() => set("classical")} />
            </div>
            <a href={hrefOf("hybrid")} className="w-link w-link--start">
              How the two addresses work
            </a>
          </Card>
          <Card title={note.title} className="w-chain">
            <p className="w-muted">{note.body}</p>
            <p className="w-chain__tip" data-testid="chain-tip">
              <span key={chain.tip ?? 0} className="w-chain__tick" aria-hidden="true" />
              {chain.tip !== null ? `Block ${chain.tip.toLocaleString("en-US")}` : "Waiting for the first read"}
            </p>
          </Card>
        </div>
      </div>
    </>
  );
}
