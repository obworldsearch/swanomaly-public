// Address (§17.2): its sphere among the others, balance, protection (hybrid or classical), its blocks along the chain, what it was paid
// for shares, and its transactions. Each part is read on its own: a list that does not answer never hides the balance.
import type { Metadata } from "next";
import Link from "next/link";
import { notFound } from "next/navigation";

import { ApiError } from "@swanomaly/sdk";
import { EmptyState } from "@swanomaly/ui/components";
import { Stage } from "@swanomaly/ui/stage";

import { Draw } from "@/components/Draw";
import { AddressHistory } from "@/components/AddressHistory";
import { AddressLine } from "@/components/AddressLine";
import { PagedRows } from "@/components/Paged";
import { LoadError } from "@/components/Phase";
import { SimChip } from "@/components/Sigil";
import { Kv, Meter, Stat, Strip } from "@/components/ui";
import { api } from "@/lib/api";
import { chainPack } from "@/lib/chain-index";
import { figure, protection, protectionKind, short, utc } from "@/lib/format";
import { networkOfAddress } from "@/lib/net-name";
import { size, tipOf } from "@/lib/pack";
import { scenePeople, SPHERES } from "@/lib/scene-data";
import { coin, count, share, simIn } from "@/lib/view";
import { complete } from "@/lib/rewards-csv";
import { readWallets } from "@/lib/wallets";

export const dynamic = "force-dynamic";

export async function generateMetadata({ params }: { params: Promise<{ address: string }> }): Promise<Metadata> {
  return { title: `Address ${short((await params).address, 8)}` };
}

const KIND_TEXT = { hybrid: "Hybrid: Ed25519 + ML-DSA-65", classical: "Classical: Ed25519", multisig: "Several signatures" } as const;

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
  const [txs, rewards, pack, wallets, tables] = await Promise.all([
    client.addressTransactions(address, 50).catch(() => null),
    client.rewards(address, { limit: 50 }).catch(() => null),
    chainPack().catch(() => null),
    readWallets().catch(() => null),
    client.tables().catch(() => null),
  ]);
  const registry = (tables ?? []).map(({ table_id, code, name }) => ({ table_id, code, name }));
  const kind = protectionKind(account);
  const net = networkOfAddress(account.address);
  const at = wallets?.list.findIndex((a) => a.address === account.address) ?? -1;
  const seen = at >= 0 ? wallets!.list[at]!.first : null;
  const who = pack?.who.indexOf(account.address) ?? -1;
  const won = pack && who >= 0 ? pack.m.flatMap((m, i) => (m === who && pack.from + i > 0 ? [i] : [])) : [];
  const mined = pack ? size(pack) - (pack.from === 0 ? 1 : 0) : 0;
  const whole = pack?.from === 0;
  const per = [...won.reduce((m, i) => m.set(pack!.id[i]!, (m.get(pack!.id[i]!) ?? 0) + 1), new Map<number, number>())].sort((a, b) => b[1] - a[1]);
  const waiting = Math.max(0, account.balance - account.spendable);
  return (
    <>
      <Stage scene={at >= 0 && at < SPHERES ? { kind: "people", people: scenePeople(wallets!.list, wallets!.held), focus: at } : { kind: "haze" }} sceneKey={`address-${account.address}`} size="short">
        <p className="v-over">Address{net && net.id !== "mainnet" ? `, ${net.label}` : ""}</p>
        <h1 className="v-h1 is-md v-fig">
          {coin(account.balance)} <small>SWNM</small>
        </h1>
        <div className="v-gap-s">
          <AddressLine value={account.address} />
        </div>
        {at >= 0 && wallets!.held > 0 ? (
          <p className="v-lede">
            {share(account.balance / wallets!.held)} of all balances. Rank {count(at + 1)} of {count(Math.max(wallets!.total, wallets!.list.length))}.
          </p>
        ) : null}
      </Stage>
      <section className="v-sec is-tight">
        <Strip label="Address at a glance">
          <Stat value={coin(account.spendable)} label="SWNM can be spent now" />
          <Stat value={coin(waiting)} label="SWNM not spendable yet" />
          {pack ? <Stat value={count(won.length)} label={whole ? "blocks won" : `blocks won, last ${count(mined)}`} /> : null}
          {pack && mined > 0 ? <Stat value={share(won.length / mined)} label={whole ? "of all blocks" : "of those blocks"} /> : null}
          <Stat value={figure(account.nonce)} label={account.nonce === 1 ? "transaction sent" : "transactions sent"} />
        </Strip>
      </section>
      {pack && won.length ? (
        <section className="v-sec is-tight" aria-labelledby="line">
          <h2 className="v-h3" id="line">
            Its blocks on the chain
          </h2>
          <p className="v-small v-faint">
            From {whole ? "genesis" : `block ${count(pack.from)}`} on the left to block {count(tipOf(pack))} on the right. Each bright line is a block won by this address.
          </p>
          <Draw
            className="v-code v-gap-s"
            box={`0 0 ${size(pack)} 74`}
            label={`${count(won.length)} blocks won out of ${count(mined)}`}
            shapes={[
              ["path", { className: "a", d: `M0 37H${size(pack)}` }],
              ["path", { className: "b", d: won.map((i) => `M${i + 0.5} 0V74`).join("") }],
            ]}
          />
        </section>
      ) : null}
      <section className="v-sec is-tight">
        <div className="v-cols">
          <div className="v-c6">
            <h2 className="v-h3">Blocks won</h2>
            {rewards === null ? (
              <p className="v-dim">The rewards did not load. Reload the page to try again.</p>
            ) : (
              <PagedRows
                caption="Latest blocks won by this address"
                per={10}
                empty="No block won yet."
                heads={[{ head: "Block" }, { head: "Simulation" }, { head: "Reward, SWNM", num: true }]}
                rows={rewards.blocks.map((b) => ({ key: String(b.height), cells: [<Link key="b" className="is-row v-fig" href={`/block/${b.height}`} title={utc(b.timestamp)}>{count(b.height)}</Link>, <SimChip key="s" sim={simIn(registry, b.table_id)} />, coin(b.reward + (b.listing_reward ?? 0), 4)] }))}
              />
            )}
            {rewards && rewards.blocks.length === 50 ? <p className="v-small v-faint v-gap-s">The latest 50.</p> : null}
          </div>
          <div className="v-c6">
            <h2 className="v-h3">Paid for shares</h2>
            {rewards === null ? (
              <p className="v-dim">The rewards did not load. Reload the page to try again.</p>
            ) : (
              <PagedRows
                caption="Latest payments for shares"
                per={10}
                empty="No share paid yet."
                heads={[{ head: "Block" }, { head: "Shares", num: true }, { head: "SWNM", num: true }]}
                rows={rewards.shares.map((r) => ({ key: String(r.height), cells: [<Link key="b" className="is-row v-fig" href={`/block/${r.height}`} title={utc(r.timestamp)}>{count(r.height)}</Link>, `${count(r.shares)} of ${count(r.paid)}`, coin(r.amount, 4)] }))}
              />
            )}
            {rewards && rewards.shares.length === 50 ? <p className="v-small v-faint v-gap-s">The latest 50.</p> : null}
          </div>
          {rewards && rewards.blocks.length + rewards.shares.length > 0 && complete(rewards) ? (
            <div className="v-c12">
              <a className="v-btn" href={`/address/${account.address}/rewards.csv`} download>
                Download every reward (CSV)
              </a>
              <p className="v-small v-faint v-gap-s">One line per block won and per share payment, with the date, the block and the exact amount.</p>
            </div>
          ) : null}
          {per.length ? (
            <div className="v-c6">
              <h2 className="v-h3">Blocks won per simulation</h2>
              <PagedRows
                caption="Blocks won per simulation"
                heads={[{ head: "Simulation" }, { head: "Against the most won" }, { head: "Blocks", num: true }]}
                rows={per.map(([id, n]) => ({ key: String(id), cells: [<SimChip key="s" sim={simIn(registry, id)} full />, <Meter key="m" part={n / per[0]![1]} />, count(n)] }))}
              />
            </div>
          ) : null}
          <div className="v-c6">
            <h2 className="v-h3">Protection</h2>
            <Kv rows={[["Signature", KIND_TEXT[kind]], seen !== null && ["First seen", <Link key="f" className="v-link is-plain" href={`/block/${seen}`}>{`Block ${count(seen)}`}</Link>]]} />
            <p className="v-small v-dim v-gap-s">{protection(account)}</p>
          </div>
        </div>
      </section>
      <section className="v-sec is-tight" aria-labelledby="history">
        <div className="v-hd">
          <div>
            <h2 id="history" className="v-h2">
              Transactions
            </h2>
            <p className="v-lede">The latest 50. Mining rewards are listed apart, above. Select a column heading to sort.</p>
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
    </>
  );
}
