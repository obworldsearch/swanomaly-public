"use client";
// Selection bias, felt rather than explained. Every dot is a draw from the SAME random source, so nothing is special. Keep only the most
// extreme few and call them winners: they look strong, and their average sits far from everyone's. That gap is selection, not a finding,
// which is why mining proposes and never proves.
//
// A toy: the numbers are drawn in the visitor's browser and shown only as positions. No figure is printed, and no data of the network is
// used. Without script the page prints a still of the same idea in words.
import { useEffect, useId, useMemo, useState } from "react";

import { Button } from "../components/Button.tsx";
import { BIAS } from "./content.ts";
import { BIAS_HI, BIAS_LO, BIAS_N, averages, draw } from "./logic.ts";

const W = 980;
const H = 250;
const X = (v: number) => 30 + ((v - BIAS_LO) / (BIAS_HI - BIAS_LO)) * (W - 60);

export function SelectionBias() {
  const id = useId();
  const [ready, setReady] = useState(false);
  const [seed, setSeed] = useState(7);
  const [pct, setPct] = useState(10);
  useEffect(() => setReady(true), []);
  const dots = useMemo(() => draw(seed), [seed]);
  const a = useMemo(() => averages(dots.map((d) => d.v), pct / 100), [dots, pct]);

  return (
    <div className="dsc-bias" data-ready={ready || undefined}>
      <svg className="dsc-bias__svg" viewBox={`0 0 ${W} ${H}`} role="img" aria-label={`A strip of ${BIAS_N} dots drawn from one random source. The most extreme ${pct} percent are marked as winners. The average of the winners sits to the right of the average of everyone, although every dot comes from the same source.`}>
        <line className="dsc-bias__axis" x1={X(BIAS_LO)} x2={X(BIAS_HI)} y1={H - 34} y2={H - 34} />
        <g key={seed} className="dsc-bias__dots">
          {dots.map((d, i) => (
            <circle key={i} className="dsc-bdot" data-win={d.v >= a.cut || undefined} cx={X(d.v)} cy={50 + d.lane * (H - 120)} r="5" />
          ))}
        </g>
        <line className="dsc-bias__cut" x1={X(a.cut)} x2={X(a.cut)} y1={20} y2={H - 34} />
        <line className="dsc-bias__mark" data-kind="all" x1={X(a.all)} x2={X(a.all)} y1={14} y2={H - 28} />
        <line className="dsc-bias__mark" data-kind="win" x1={X(a.winners)} x2={X(a.winners)} y1={14} y2={H - 28} />
      </svg>

      <ul className="dsc-bias__legend" role="list">
        <li data-kind="win">
          <span aria-hidden="true" />
          {BIAS.winners}
        </li>
        <li data-kind="all">
          <span aria-hidden="true" />
          {BIAS.everyone}
        </li>
      </ul>

      <div className="dsc-bias__controls">
        <div className="dsc-bias__field">
          <label htmlFor={`${id}-keep`} className="dsc-label">
            {BIAS.controlLabel}: <output htmlFor={`${id}-keep`}>{pct} percent</output>
          </label>
          <input id={`${id}-keep`} className="dsc-range" type="range" min={2} max={50} step={1} value={pct} disabled={!ready} onChange={(e) => setPct(Number(e.target.value))} />
        </div>
        <Button variant="secondary" iconStart="refresh" disabled={!ready} onClick={() => setSeed((s) => s + 1)}>
          {BIAS.rerollLabel}
        </Button>
      </div>
      <p className="dsc-bias__read" role="status" aria-live="polite">
        Same source, same chance for every dot. Keeping only the top {pct} percent still pushes the winners&apos; average away from everyone&apos;s. That gap is selection, not a finding.
      </p>
      <p className="dsc-fine">{BIAS.toy}</p>
    </div>
  );
}
