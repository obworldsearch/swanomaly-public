// The public record of a block: what was paid for and where its reward goes (ADR 0140: miners 90%, Development Fund 10%).
// Only public chain data. The split is drawn as one bar and always listed in words and figures next to it.
import { Draw, type Shape } from "@/components/Draw";
import Link from "next/link";

import { Amount } from "@swanomaly/ui/components";
import type { Block, Proof } from "@swanomaly/sdk";

import { AddressLine } from "./AddressLine";
import { familyOfTable } from "@/lib/activity";
import type { TableLite } from "@/lib/chain";

export function BlockRecord({ block, sharesPaid, listingReward, tables, proof }: { block: Block; sharesPaid: number; listingReward: number | null | undefined; tables: TableLite[] | null; proof: Proof | null | undefined }) {
  const table = tables?.find((t) => t.table_id === block.table_id);
  const bits = Number(block.rarity_bits);
  const record: [string, string][] = [
    ["Table", table ? `${table.name} (${table.code})` : `table ${block.table_id}`],
    ["Family", familyOfTable(block.table_id)?.name ?? table?.family ?? "unavailable"],
    ["Rarity", `${block.rarity_bits} bits`],
    ["Odds", `1 in 2^${block.rarity_bits} attempts (about 1 in ${Math.round(2 ** bits).toLocaleString("en-US")})`],
    ["Shares paid", sharesPaid.toLocaleString("en-US")],
  ];
  const r = proof?.rewards;
  const rewards: { label: string; value: number; seg?: number }[] = r
    ? [
        { label: "Subsidy", value: r.subsidy },
        { label: "Transaction fees", value: r.fees },
        { label: "Block winner (miners)", value: r.winner, seg: 1 },
        { label: "Added to the share pool (miners)", value: r.round_pool, seg: 2 },
        { label: "Development Fund, operations", value: r.founder_operations, seg: 3 },
        { label: "Development Fund, vesting", value: r.founder_vesting, seg: 3 },
        { label: "Fees burned", value: r.fee_burn, seg: 4 },
      ]
    : [];
  // The bar: the four destinations of what the block creates, as parts of their total.
  const parts = [1, 2, 3, 4].map((seg) => ({ seg, value: rewards.filter((x) => x.seg === seg).reduce((n, x) => n + x.value, 0) }));
  const total = parts.reduce((n, p) => n + p.value, 0);
  let at = 0;
  return (
    <>
      <section aria-labelledby="record" className="card">
        <div className="card-head">
          <h2 id="record" className="t-h2">
            Public record
          </h2>
        </div>
        <dl className="facts">
          {record.map(([label, value]) => (
            <div key={label}>
              <dt>{label}</dt>
              <dd>{value}</dd>
            </div>
          ))}
          <div>
            <dt>Block winner</dt>
            <dd>
              <AddressLine value={block.miner} />
              <Link href={`/address/${block.miner}`} className="ex-link">
                View address
              </Link>
            </dd>
          </div>
        </dl>
      </section>
      <section aria-labelledby="rewards" className="card">
        <div className="card-head">
          <h2 id="rewards" className="t-h2">
            Reward breakdown
          </h2>
        </div>
        {rewards.length === 0 ? (
          <p className="ex-unknown">Unavailable: the API has no reward data for this block.</p>
        ) : (
          <>
            {total > 0 ? (
              <Draw
                className="ex-split-bar"
                box="0 0 100 8"
                label="Split of what the block creates: winner, share pool, Development Fund, burned fees"
                shapes={parts.flatMap((p): Shape[] => {
                  const w = (p.value / total) * 100;
                  const x = at;
                  at += w;
                  return w > 0 ? [["rect", { className: `ex-seg-${p.seg}`, x, y: 0, width: Math.max(0.6, w - 0.4), height: 8, rx: 1.5 }]] : [];
                })}
              />
            ) : null}
            <dl className="ex-rewards">
              {rewards.map((x) => (
                <div key={x.label} data-seg={x.seg}>
                  <dt>
                    {x.seg ? <span className={`ex-key ex-seg-${x.seg}`} aria-hidden="true" /> : null}
                    {x.label}
                  </dt>
                  <dd>
                    <Amount value={x.value} />
                  </dd>
                </div>
              ))}
            </dl>
          </>
        )}
        {sharesPaid > 0 ? (
          <dl className="ex-rewards">
            <div>
              <dt>Block builder, for listing shares (paid from the share pool)</dt>
              <dd>{listingReward === null || listingReward === undefined ? "being read, reload shortly" : <Amount value={listingReward} />}</dd>
            </div>
          </dl>
        ) : null}
      </section>
    </>
  );
}
