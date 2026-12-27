// Address (§17.2): balance, how the account is protected (hybrid or classical), and its transactions in the component
// library's table. The first and last six characters of the address stand out (§17.9).
import type { Metadata } from "next";
import { notFound } from "next/navigation";

import { ApiError } from "@swanomaly/sdk";
import { Amount, Badge, EmptyState, StatTile } from "@swanomaly/ui/components";

import { AddressHistory } from "@/components/AddressHistory";
import { AddressLine } from "@/components/AddressLine";
import { Crumbs } from "@/components/Crumbs";
import { api } from "@/lib/api";
import { figure, protection, protectionKind, short } from "@/lib/format";
import { networkOfAddress } from "@/lib/net-name";

import "../../net.css";
import { LoadError } from "@/components/Phase";

export const dynamic = "force-dynamic";

export async function generateMetadata({ params }: { params: Promise<{ address: string }> }): Promise<Metadata> {
  return { title: `Address ${short((await params).address, 8)}` };
}

const KIND_TEXT = { hybrid: "Hybrid", classical: "Classical", multisig: "Multisig" } as const;
const KIND_ICON = { hybrid: "shield-check", classical: "shield-check", multisig: "layers" } as const;

export default async function AddressPage({ params }: { params: Promise<{ address: string }> }) {
  const { address } = await params;
  const client = api();
  let account;
  try {
    account = await client.account(address);
  } catch (e) {
    if (e instanceof ApiError && e.status === 404) notFound();
    // The API answers 400 for a bad address and also when its node does not answer: only the first is a missing page.
    if (e instanceof ApiError && e.status === 400 && (await client.network().then((n) => n.node !== null).catch(() => false))) notFound();
    throw e;
  }
  // The history is read after the balance and fails on its own: the balance must still show.
  const txs = await client.addressTransactions(address, 50).catch(() => null);
  const kind = protectionKind(account);
  const net = networkOfAddress(account.address);
  return (
    <div className="ex-main ex-stack">
      <div>
        <Crumbs items={[{ label: "Overview", href: "/" }, { label: "Address" }]} />
        <header className="ex-pagehead">
          <div>
            <p className="t-eyebrow ex-eyebrow">
              Address {net ? <Badge tone="neutral">{net.label}</Badge> : null}
            </p>
            <h1 className="t-headline">{short(account.address, 8)}</h1>
            <AddressLine value={account.address} />
          </div>
          <Badge tone={kind === "hybrid" ? "success" : "neutral"} icon={KIND_ICON[kind]}>
            {KIND_TEXT[kind]} address
          </Badge>
        </header>
      </div>

      <section className="ex-figures ex-figures--page ex-figures--amounts" aria-label="Balance">
        <StatTile size="lg" label="Balance" value={<Amount value={account.balance} size="lg" />} />
        <StatTile size="lg" label="Spendable" value={<Amount value={account.spendable} size="lg" />} />
        <StatTile size="lg" label="Transactions sent" value={figure(account.nonce)} />
        <StatTile size="lg" label="Protection" value={KIND_TEXT[kind]} unit={kind === "multisig" ? undefined : kind === "hybrid" ? "Ed25519 + ML-DSA-65" : "Ed25519"} />
      </section>
      <p className="card-note ex-protection">{protection(account)}</p>

      <section aria-labelledby="history" className="card">
        <div className="card-head">
          <div>
            <h2 id="history" className="t-h2">
              Transactions
            </h2>
            <p className="card-note">The latest 50. Select a column heading to sort.</p>
          </div>
        </div>
        {txs === null ? (
          <LoadError title="The history did not load" headingLevel={3}>
            The balance above is current, but the API did not answer for the list of transactions. Reload the page to try again.
          </LoadError>
        ) : txs.length === 0 ? (
          <EmptyState title="No transaction for this address yet" icon="inbox" headingLevel={3}>
            Transfers sent from or to this address appear here once a block includes them.
          </EmptyState>
        ) : (
          <AddressHistory
            rows={txs.map((t) => ({
              id: t.id,
              height: t.height,
              kind: t.kind,
              direction: t.sender === address ? "out" : "in",
              amount: t.amount,
              other: t.sender === address ? t.recipient : t.sender,
            }))}
          />
        )}
      </section>
    </div>
  );
}
