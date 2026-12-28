"use client";
import { useMemo, useState } from "react";

import type { Source } from "@/lib/research";
import { subjectName } from "@/lib/subjects";

import { Paged } from "./Paged";

export function SourceTable({ list }: { list: Source[] }) {
  const [q, setQ] = useState("");
  const rows = useMemo(() => {
    const w = q.trim().toLowerCase();
    return list.map((s, i) => ({ ...s, i })).filter((s) => !w || `${s.name} ${s.licence} ${subjectName(s.domain)}`.toLowerCase().includes(w));
  }, [list, q]);
  return (
    <>
      <div className="v-tools">
        <input className="v-field" type="search" value={q} onChange={(e) => setQ(e.target.value)} placeholder="Search the sources" aria-label="Search the sources" />
      </div>
      <Paged
        caption="Data sources"
        per={25}
        rows={rows}
        keyOf={(s) => String(s.i)}
        cols={[
          {
            id: "name",
            head: "Source",
            wrap: true,
            cell: (s) =>
              s.url ? (
                <a className="v-link is-plain" href={s.url} rel="noopener noreferrer">
                  {s.name}
                </a>
              ) : (
                s.name
              ),
          },
          { id: "subject", head: "Subject", wide: true, cell: (s) => subjectName(s.domain) },
          { id: "period", head: "Period", wide: true, wrap: true, cell: (s) => s.period },
          { id: "licence", head: "Licence", wrap: true, cell: (s) => <span className="v-dim v-small">{s.licence}</span> },
        ]}
      />
    </>
  );
}
