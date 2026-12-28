"use client";
// The estimator of the mining guide: the speed of a machine on each simulation, and what it gives on average at the present difficulty.
import { useId, useState } from "react";

import { estimate, readable } from "@/lib/estimate";

export interface EstimatorRow {
  code: string;
  name: string;
  bits: number;
  cpu: number;
  gpu: number;
}

type Preset = "cpu" | "gpu";
const speeds = (rows: readonly EstimatorRow[], p: Preset) => Object.fromEntries(rows.map((r) => [r.code, String(r[p])]));

export function Estimator({ rows, height, initial = "gpu" }: { rows: readonly EstimatorRow[]; height: number; initial?: Preset }) {
  const id = useId();
  const [values, setValues] = useState<Record<string, string>>(() => speeds(rows, initial));
  const [preset, setPreset] = useState<Preset | null>(initial);
  const e = estimate(rows.map((r) => ({ bits: r.bits, speed: Number(values[r.code]) || 0 })), height);
  const days = e.blocksPerDay > 0 ? 1 / e.blocksPerDay : null;
  const pick = (p: Preset) => {
    setPreset(p);
    setValues(speeds(rows, p));
  };
  return (
    <div className="est">
      <div className="est-in">
        <div className="est-presets" role="group" aria-label="Start from a measured machine">
          {(["gpu", "cpu"] as const).map((p) => (
            <button key={p} type="button" className="v-btn" aria-pressed={preset === p} onClick={() => pick(p)}>
              {p === "gpu" ? "RTX 5070 Ti laptop" : "24-thread processor"}
            </button>
          ))}
        </div>
        <p className="text-14">Or type your own speeds, in runs per second, as the miner&apos;s benchmark prints them.</p>
        <div className="est-fields">
          {rows.map((r) => (
            <label key={r.code} htmlFor={`${id}-${r.code}`}>
              <span>
                {r.name} <small>{r.code}</small>
              </span>
              <input
                id={`${id}-${r.code}`}
                className="v-field"
                type="number"
                inputMode="decimal"
                min={0}
                step="any"
                value={values[r.code] ?? ""}
                onChange={(ev) => {
                  setPreset(null);
                  setValues((v) => ({ ...v, [r.code]: ev.target.value }));
                }}
              />
            </label>
          ))}
        </div>
      </div>
      <div className="est-out" aria-live="polite">
        <p className="est-big">
          <span className="v-fig">{readable(e.swnmPerDay)}</span> SWNM a day, on average
        </p>
        <dl className="v-kv">
          <dt>Shares found</dt>
          <dd>{readable(e.sharesPerDay)} a day</dd>
          <dt>Blocks won</dt>
          <dd>{days === null ? "None" : e.blocksPerDay >= 1 ? `${readable(e.blocksPerDay)} a day` : `One every ${readable(days)} days`}</dd>
          <dt>Part of the network</dt>
          <dd>{e.part > 0 ? `${readable(e.part * 100)} %` : "0 %"}</dd>
        </dl>
      </div>
    </div>
  );
}
