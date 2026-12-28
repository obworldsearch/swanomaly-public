"use client";
// Every signal of the star search. The list (thousands of rows) is read after the page has shown, from this server.
import Link from "next/link";
import { useEffect, useMemo, useState } from "react";

import type { SignalRow } from "@/lib/research";
import { count, fixed } from "@/lib/view";

import { Paged } from "./Paged";

export function SignalTable({ outcomes, first }: { outcomes: { key: string; name: string; n: number }[]; first: SignalRow[] }) {
  const [all, setAll] = useState<SignalRow[]>(first);
  const [state, setState] = useState<"reading" | "all" | "part">("reading");
  const [q, setQ] = useState("");
  const [only, setOnly] = useState("");
  useEffect(() => {
    let live = true;
    fetch("/research/signals.json")
      .then((r) => (r.ok ? (r.json() as Promise<SignalRow[]>) : Promise.reject(new Error(String(r.status)))))
      .then((s) => {
        if (!live) return;
        setAll(s);
        setState("all");
      })
      .catch(() => live && setState("part"));
    return () => {
      live = false;
    };
  }, []);
  const names = useMemo(() => new Map(outcomes.map((o) => [o.key, o.name])), [outcomes]);
  const rows = useMemo(() => all.filter((s) => (!only || s[8] === only) && String(s[0]).startsWith(q.trim())), [all, only, q]);
  return (
    <>
      <div className="v-tools">
        <input className="v-field" type="search" inputMode="numeric" value={q} onChange={(e) => setQ(e.target.value)} placeholder="Star number (TIC)" aria-label="Star number" />
        <select className="v-field" value={only} onChange={(e) => setOnly(e.target.value)} aria-label="Outcome">
          <option value="">Every outcome</option>
          {outcomes.map((o) => (
            <option key={o.key} value={o.key}>
              {o.name} ({count(o.n)})
            </option>
          ))}
        </select>
        <span className="v-small v-faint" role="status">
          {state === "reading" ? "Reading the full list" : state === "part" ? "Only the first signals loaded. Reload the page to try again." : `${count(rows.length)} signals`}
        </span>
      </div>
      <Paged
        caption="Star signals"
        per={25}
        rows={rows}
        keyOf={(s) => `${s[0]}-${s[1]}-${s[2]}`}
        cols={[
          { id: "star", head: "Star", cell: (s) => <Link className="is-row" href={`/research/star/${s[0]}`}>{`TIC ${s[0]}`}</Link> },
          { id: "out", head: "Outcome", wrap: true, cell: (s) => names.get(s[8]) ?? s[8] },
          { id: "period", head: "Period, days", num: true, cell: (s) => fixed(s[3], 4) },
          { id: "depth", head: "Depth, ppm", num: true, cell: (s) => (s[5] < 1 ? count(s[5] * 1e6) : <span className="v-faint">not real</span>) },
          { id: "hours", head: "Hours", num: true, wide: true, cell: (s) => fixed(s[4], 2) },
          { id: "n", head: "Transits", num: true, wide: true, cell: (s) => count(s[7]) },
          { id: "snr", head: "Signal to noise", num: true, cell: (s) => fixed(s[6], 1) },
        ]}
      />
    </>
  );
}
