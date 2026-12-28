"use client";
// Results and failures of every study, filtered by words, level and subject.
import { useMemo, useState } from "react";

import type { Failure, Finding } from "@/lib/research";
import { SUBJECTS } from "@/lib/subjects";
import { plural } from "@/lib/view";

import { FailureLine, FindingLine } from "./research";

export function ResultList({ found, failed, levels }: { found: Finding[]; failed: Failure[]; levels: string[] }) {
  const [q, setQ] = useState("");
  const [level, setLevel] = useState("");
  const [subject, setSubject] = useState("");
  const [good, bad] = useMemo(() => {
    const w = q.trim().toLowerCase();
    const has = (r: { title: string; text: string; domain: string }) => (!subject || r.domain === subject) && (!w || `${r.title} ${r.text}`.toLowerCase().includes(w));
    return [level === "failure" ? [] : found.filter((r) => (!level || r.level === level) && has(r)), level && level !== "failure" ? [] : failed.filter(has)];
  }, [found, failed, q, level, subject]);
  return (
    <>
      <div className="v-tools">
        <input className="v-field" type="search" value={q} onChange={(e) => setQ(e.target.value)} placeholder="Search the results" aria-label="Search the results" />
        <select className="v-field" value={level} onChange={(e) => setLevel(e.target.value)} aria-label="Level">
          <option value="">Every level</option>
          {levels.map((l) => (
            <option key={l} value={l}>
              {l}
            </option>
          ))}
          <option value="failure">failures</option>
        </select>
        <select className="v-field" value={subject} onChange={(e) => setSubject(e.target.value)} aria-label="Subject">
          <option value="">Every subject</option>
          {SUBJECTS.map((s) => (
            <option key={s.code} value={s.code}>
              {s.name}
            </option>
          ))}
        </select>
      </div>
      <p className="v-small v-faint" role="status">
        {plural(good.length, "result")}, {plural(bad.length, "failure")}
      </p>
      {good.map((r) => (
        <FindingLine key={r.id} r={r} />
      ))}
      {bad.map((r, i) => (
        <FailureLine key={`${r.domain}-${i}`} r={r} />
      ))}
      {good.length + bad.length === 0 ? <p className="v-dim">Nothing matches.</p> : null}
    </>
  );
}
