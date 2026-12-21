"use client";
// Blocks won per table over the window the page holds, each table with its family colour and its label. A ribbon on top shows
// the whole window at once (one segment per table, in the table's family colour); below it a bar per table. When the registry
// gives every active table the same draw weight, a marker on each bar shows where an equal share would end, so a lucky
// or unlucky stretch reads at a glance. The bar is an SVG (no inline style): a table with no win in the window shows an empty
// track and a plain "0".
import Link from "next/link";
import { useMemo } from "react";

import { equalWeights, famClass, tableActivity, type RegistryTable } from "@/lib/activity";
import { figure } from "@/lib/format";

import type { ChainBlock } from "./ChainProvider";

/** Tenths of a percent as "14.3 %". */
function pct(n: number, of: number): string {
  const t = Math.round((n * 1000) / Math.max(1, of));
  return `${Math.floor(t / 10)}.${t % 10} %`;
}

export function TableActivity({ tables, blocks }: { tables: RegistryTable[]; blocks: ChainBlock[] }) {
  const report = useMemo(() => tableActivity(tables, blocks), [tables, blocks]);
  const equal = useMemo(() => equalWeights(tables), [tables]);
  const count = report.rows.length;
  const expected = equal && count > 0 ? 1 / count : null;
  const top = Math.max(1, ...report.rows.map((r) => r.blocks));
  // Bars share one scale: the busiest table, or twice the equal share if that is larger, so the marker is always inside the track.
  const full = Math.max(top / Math.max(1, report.window), expected !== null ? expected * 1.8 : 0, 0.0001);
  let x = 0;
  return (
    <>
      {report.window > 0 ? (
        <svg className="ex-ribbon" viewBox="0 0 100 4" preserveAspectRatio="none" aria-hidden="true">
          <rect className="ex-ribbon__empty" x="0" y="0" width="100" height="4" rx="2" />
          {report.rows.map((r) => {
            const w = (r.blocks / report.window) * 100;
            const at = x;
            x += w;
            return w > 0 ? <rect key={r.tableId} className={famClass(r.tableId)} x={at} y="0" width={Math.max(0.4, w)} height="4" /> : null;
          })}
        </svg>
      ) : null}
      <ul className="ex-activity" role="list">
        {report.rows.map((r) => (
          <li key={r.tableId} className={famClass(r.tableId)}>
            <Link href={`/tables/${r.code}`} className="ex-activity__row">
              <span className="ex-activity__label">
                <span className="fchip">
                  <code>{r.code}</code>
                </span>
                <span className="ex-activity__name">{r.name}</span>
              </span>
              <svg className="ex-activity__bar" viewBox="0 0 100 6" preserveAspectRatio="none" aria-hidden="true">
                <rect className="ex-activity__track" x="0" y="0" width="100" height="6" rx="3" />
                {r.blocks > 0 ? <rect className="ex-activity__fill" x="0" y="0" width={Math.max(3, (r.blocks / Math.max(1, report.window) / full) * 100)} height="6" rx="3" /> : null}
                {expected !== null ? <line className="ex-activity__mark" x1={(expected / full) * 100} x2={(expected / full) * 100} y1="0" y2="6" /> : null}
              </svg>
              <span className="ex-activity__n">
                {figure(r.blocks)}
                <span className="sr-only">
                  {" "}
                  of {figure(report.window)} blocks, {pct(r.blocks, report.window)}
                </span>
              </span>
            </Link>
          </li>
        ))}
      </ul>
      <p className="card-note ex-activity__legend">
        Blocks won in the last {figure(report.window)} mined blocks.
        {expected !== null ? ` Every table has the same weight in the registry, so an equal share is 1 in ${count} (${pct(1, count)}): the tick on each bar.` : ""}
        {report.elsewhere > 0 ? ` ${figure(report.elsewhere)} more were won on a table that is not listed as active.` : ""}
      </p>
    </>
  );
}
