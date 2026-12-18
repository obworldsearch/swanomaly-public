"use client";
// Blocks won per table over the window the page holds, each table with its family colour and its label. The bar is an SVG
// (no inline style): a table with no win in the window shows an empty track and a plain "0".
import Link from "next/link";
import { useMemo } from "react";

import { famClass, tableActivity, type RegistryTable } from "@/lib/activity";
import { figure } from "@/lib/format";

import type { ChainBlock } from "./ChainProvider";

export function TableActivity({ tables, blocks }: { tables: RegistryTable[]; blocks: ChainBlock[] }) {
  const report = useMemo(() => tableActivity(tables, blocks), [tables, blocks]);
  const top = Math.max(1, ...report.rows.map((r) => r.blocks));
  return (
    <>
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
                {r.blocks > 0 ? <rect className="ex-activity__fill" x="0" y="0" width={Math.max(3, (r.blocks / top) * 100)} height="6" rx="3" /> : null}
              </svg>
              <span className="ex-activity__n">
                {figure(r.blocks)}
                <span className="sr-only"> of {figure(report.window)} blocks</span>
              </span>
            </Link>
          </li>
        ))}
      </ul>
      <p className="card-note">
        Blocks won in the last {figure(report.window)} mined blocks.
        {report.elsewhere > 0 ? ` ${figure(report.elsewhere)} more were won on a table that is not listed as active.` : ""}
      </p>
    </>
  );
}
