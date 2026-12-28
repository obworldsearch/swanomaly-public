"use client";
// The rows of a list of blocks, the same on every page that shows one.
import Link from "next/link";
import { useMemo } from "react";

import { type ChainPack, row, settled } from "@/lib/pack";
import { count, endAddress, fixed, type Registry, simIn } from "@/lib/view";

import { Paged, type PagedCol } from "./Paged";
import { RelTime } from "./RelTime";
import { SimChip } from "./Sigil";

type Row = ReturnType<typeof row> & { at: number };

export function BlocksTable({ pack, registry, only, per = 20, hide = [], caption = "Blocks, newest first", most }: { pack: ChainPack; registry: Registry; only?: (r: Row) => boolean; per?: number; hide?: readonly string[]; caption?: string; most?: number }) {
  const rows = useMemo(() => {
    const at = settled(pack);
    const all = pack.id.map((_, i): Row => ({ ...row(pack, i), at: at[i]! })).reverse();
    const kept = only ? all.filter(only) : all;
    return most ? kept.slice(0, most) : kept;
  }, [pack, only, most]);
  const cols: PagedCol<Row>[] = [
    { id: "height", head: "Block", cell: (b) => <Link className="is-row v-fig" href={`/block/${b.height}`}>{count(b.height)}</Link> },
    { id: "when", head: "When", cell: (b) => <span className="v-dim"><RelTime timestamp={b.at} /></span> },
    { id: "sim", head: "Simulation", cell: (b) => <SimChip sim={simIn(registry, b.table_id)} /> },
    { id: "winner", head: "Winner", cell: (b) => (b.height === 0 ? "Genesis" : <Link className="v-mono" href={`/address/${b.miner}`}>{endAddress(b.miner)}</Link>) },
    { id: "shares", head: "Paid shares", num: true, cell: (b) => count(b.share_count) },
    { id: "tx", head: "Transactions", num: true, wide: true, cell: (b) => count(b.tx_count) },
    { id: "bits", head: "Difficulty", num: true, wide: true, cell: (b) => fixed(b.difficulty, 2) },
  ];
  return <Paged caption={caption} per={per} rows={rows} keyOf={(b) => String(b.height)} cols={cols.filter((c) => !hide.includes(c.id))} empty="No block here yet." />;
}
