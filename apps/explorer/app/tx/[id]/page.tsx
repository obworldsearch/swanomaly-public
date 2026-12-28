// Transaction (§17.2): type, status, confirmations, fee, parties and amounts. Hashes and addresses are copyable.
import type { Metadata } from "next";
import Link from "next/link";
import { notFound } from "next/navigation";

import { ApiError } from "@swanomaly/sdk";
import { memoText } from "@swanomaly/ui";
import { Amount, Icon } from "@swanomaly/ui/components";

import { AddressLine } from "@/components/AddressLine";
import { PageHead } from "@/components/PageHead";
import { api } from "@/lib/api";
import { figure, short } from "@/lib/format";

export const dynamic = "force-dynamic";

export async function generateMetadata({ params }: { params: Promise<{ id: string }> }): Promise<Metadata> {
  return { title: `Transaction ${short((await params).id)}` };
}

const words = (kind: string) => {
  const s = kind.replaceAll("_", " ");
  return s.charAt(0).toUpperCase() + s.slice(1);
};

export default async function TxPage({ params }: { params: Promise<{ id: string }> }) {
  const { id } = await params;
  const client = api();
  let t;
  try {
    t = await client.transaction(id);
  } catch (e) {
    if (e instanceof ApiError && e.status === 404) notFound();
    throw e;
  }
  // The tip is read to count confirmations; without it the count is unknown, not guessed.
  const tip = await client.status().then((s) => s.height).catch(() => null);
  const confirmations = tip === null ? null : Math.max(1, tip - t.height + 1);
  return (
    <>
      <PageHead
        crumbs={[{ label: "Overview", href: "/" }, { label: "Blocks", href: "/blocks" }, { label: `Block ${figure(t.height)}`, href: `/block/${t.height}` }, { label: "Transaction" }]}
        title={words(t.kind)}
        lede={t.amount !== null ? <><Amount value={t.amount} /> in block {figure(t.height)}.</> : `A change recorded in block ${figure(t.height)}.`}
      >
        <div className="v-gap-s">
          <AddressLine value={t.id} kind="transaction id" />
        </div>
      </PageHead>
      <div className="v-sec is-tight v-in">
      <section className="card ex-flow" aria-label="Parties and amount">
        <div className="ex-flow__side">
          <p className="t-h3">From</p>
          <AddressLine value={t.sender} />
          <Link href={`/address/${t.sender}`} className="ex-link">
            View address
          </Link>
        </div>
        <div className="ex-flow__mid">
          <Icon name="arrow-right" size={24} className="ex-flow__arrow" />
          {t.amount !== null ? <Amount value={t.amount} size="lg" /> : <span className="ex-unknown">No amount for this kind</span>}
        </div>
        <div className="ex-flow__side">
          <p className="t-h3">To</p>
          {t.recipient ? (
            <>
              <AddressLine value={t.recipient} />
              <Link href={`/address/${t.recipient}`} className="ex-link">
                View address
              </Link>
            </>
          ) : (
            <p className="t-muted">No recipient for this kind of transaction.</p>
          )}
        </div>
      </section>

      <section className="card" aria-labelledby="tx-details">
        <div className="card-head">
          <h2 id="tx-details" className="t-h2">
            Details
          </h2>
        </div>
        <dl className="facts">
          <div>
            <dt>Status</dt>
            <dd>
              Included in <Link href={`/block/${t.height}`}>block {figure(t.height)}</Link>,{" "}
              {confirmations === null ? <span className="t-muted">confirmations unknown</span> : `${figure(confirmations)} ${confirmations === 1 ? "confirmation" : "confirmations"}`}
            </dd>
          </div>
          <div>
            <dt>Fee</dt>
            <dd>
              <Amount value={t.fee} />
            </dd>
          </div>
          <div>
            <dt>Nonce</dt>
            <dd className="t-num">{figure(t.nonce)}</dd>
          </div>
          {t.table_id !== null ? (
            <div>
              <dt>Table</dt>
              <dd>
                <Link href={`/tables/${t.table_id}`}>{t.table_id}</Link>
              </dd>
            </div>
          ) : null}
          {t.memo ? (
            <>
              {memoText(t.memo)?.startsWith("0x") === false ? (
                <div>
                  <dt>Public note</dt>
                  <dd>{memoText(t.memo)}</dd>
                </div>
              ) : null}
              <div>
                <dt>Memo (hex)</dt>
                <dd className="t-mono">{t.memo}</dd>
              </div>
            </>
          ) : null}
        </dl>
      </section>
      </div>
    </>
  );
}
