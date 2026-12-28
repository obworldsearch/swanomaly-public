"use client";
// Every address, largest balance first, with a filter on any part of an address.
import Link from "next/link";
import { useMemo, useState } from "react";

import { coin, count, midAddress, share } from "@/lib/view";

import { Paged } from "./Paged";
import { Meter } from "./ui";

export interface WalletRow {
  address: string;
  balance: number;
  won: number;
  rank: number;
}

export function WalletTable({ rows, held }: { rows: WalletRow[]; held: number }) {
  const [q, setQ] = useState("");
  const wanted = q.trim().toLowerCase();
  const shown = useMemo(() => (wanted ? rows.filter((r) => r.address.includes(wanted)) : rows), [rows, wanted]);
  const top = rows[0]?.balance ?? 0;
  return (
    <>
      <div className="v-tools">
        <input className="v-field" type="search" value={q} onChange={(e) => setQ(e.target.value)} placeholder="Part of an address" aria-label="Find an address in this list" autoComplete="off" spellCheck={false} />
        <span className="v-small v-faint" role="status">
          {wanted ? `${count(shown.length)} of ${count(rows.length)}` : ""}
        </span>
      </div>
      <Paged
        caption="Addresses, largest balance first"
        per={50}
        rows={shown}
        keyOf={(r) => r.address}
        empty="No address in this list holds that text."
        cols={[
          { id: "rank", head: "Rank", cell: (r) => <span className="v-faint">{count(r.rank)}</span> },
          { id: "address", head: "Address", cell: (r) => <Link className="is-row v-mono" href={`/address/${r.address}`}>{midAddress(r.address)}</Link> },
          { id: "balance", head: "Balance, SWNM", num: true, cell: (r) => coin(r.balance) },
          { id: "bar", head: "Against the largest", wide: true, cell: (r) => <Meter part={top > 0 ? r.balance / top : 0} /> },
          { id: "part", head: "Part", num: true, cell: (r) => (held > 0 ? share(r.balance / held) : "0 %") },
          { id: "won", head: "Blocks won", num: true, wide: true, cell: (r) => count(r.won) },
        ]}
      />
    </>
  );
}
