"use client";
// A chart of a study, drawn on a canvas because some hold thousands of points: lines, points, bars, or places on a map. Pointing at a
// mark gives its value; the same values are in a table under the chart, made when it is opened.
import { useEffect, useMemo, useRef, useState } from "react";

import type { StudyChart as Data } from "@/lib/research";

const f = (v: number, d = 3): string => v.toLocaleString("en-US", { maximumFractionDigits: d });
const nice = (raw: number, whole: boolean): number => {
  const m = 10 ** Math.floor(Math.log10(raw));
  const s = ([1, 2, 2.5, 5, 10].find((k) => k * m >= raw * 0.999) ?? 10) * m;
  return whole ? Math.max(1, Math.ceil(s)) : s;
};
const tick = (v: number, year: boolean): string => {
  const a = Math.abs(v);
  if (year) return String(Math.round(v));
  return a >= 1e6 ? `${f(v / 1e6, 1)}M` : a >= 1e4 ? `${f(v / 1e3, 0)}k` : v === 0 ? "0" : f(v, a >= 100 ? 0 : a >= 1 ? 2 : 4);
};
/** Spectra of particles span decades on both axes. */
const decades = (title: string): boolean => /^(Dimuon mass|Electron pairs|Run2012B, search)/.test(title);

interface Frame {
  px: (v: number) => number;
  py: (v: number) => number;
}

function draw(c: HTMLCanvasElement, d: Data, num: boolean, at: [number, number] | null): Frame | null {
  const w = c.clientWidth;
  const h = c.clientHeight;
  const g = c.getContext("2d");
  if (!w || !h || !g) return null;
  const k = Math.min(devicePixelRatio || 1, 2);
  c.width = w * k;
  c.height = h * k;
  g.scale(k, k);
  const css = getComputedStyle(c);
  const col = (n: string) => css.getPropertyValue(n).trim();
  const ink = col("--theme-text");
  const faint = col("--v-faint");
  const log = decades(d.title);
  const lx = (v: number) => (log ? Math.log10(v) : v);
  const ly = (v: number) => (log ? Math.log10(Math.max(v, 0.7)) : v);
  const bars = d.kind === "bar" || d.kind === "hist";
  const X = d.series.flatMap((s) => s.x.map((x, i) => (num ? lx(Number(x)) : i))).filter(Number.isFinite);
  const Y = d.series.flatMap((s) => s.y.filter((y): y is number => y !== null).map(ly)).filter(Number.isFinite);
  if (!X.length || !Y.length) return null;
  const lo = (a: number[]) => a.reduce((m, v) => Math.min(m, v), Infinity);
  const hi = (a: number[]) => a.reduce((m, v) => Math.max(m, v), -Infinity);
  let [x0, x1, y0, y1] = d.kind === "map" ? [-180, 180, -90, 90] : [lo(X), hi(X), lo(Y), hi(Y)];
  if (bars) {
    y0 = Math.min(0, y0);
    y1 = Math.max(0, y1);
    const n = Math.max(1, ...d.series.map((s) => s.x.length));
    const half = n > 1 ? (x1 - x0) / (n - 1) / 2 : 0.5;
    x0 -= half;
    x1 += half;
  }
  if (x0 === x1) [x0, x1] = [x0 - 1, x1 + 1];
  if (y0 === y1) y1 = y0 + 1;
  const whole = d.series.every((s) => s.y.every((v) => v === null || Number.isInteger(v)));
  let step = 0;
  if (d.kind !== "map" && !log) {
    if (!bars) [y0, y1] = [y0 - (y1 - y0) * 0.04, y1 + (y1 - y0) * 0.04];
    step = nice((y1 - y0) / 4, whole);
    y0 = Math.floor(y0 / step + 1e-6) * step;
    y1 = Math.ceil(y1 / step - 1e-6) * step;
  }
  const [L, R, T, B] = [50, 10, 10, 24];
  const px = (v: number) => L + ((v - x0) / (x1 - x0)) * (w - L - R);
  const py = (v: number) => T + ((y1 - Math.min(y1, Math.max(y0, v))) / (y1 - y0)) * (h - T - B);
  g.font = `11.5px ${css.fontFamily}`;
  g.lineWidth = 1;
  const rows = log ? Array.from({ length: Math.max(0, Math.floor(y1) - Math.ceil(y0) + 1) }, (_, i) => Math.ceil(y0) + i) : d.kind === "map" ? [-90, -45, 0, 45, 90] : Array.from({ length: Math.round((y1 - y0) / step) + 1 }, (_, i) => y0 + i * step);
  for (const v of rows) {
    const y = Math.round(py(v)) + 0.5;
    g.strokeStyle = col("--v-line");
    g.beginPath();
    g.moveTo(L, y);
    g.lineTo(w - R, y);
    g.stroke();
    g.fillStyle = faint;
    g.textAlign = "right";
    g.fillText(log ? tick(10 ** v, false) : tick(Number(v.toPrecision(10)), false), L - 8, y + 4);
  }
  g.fillStyle = faint;
  if (num) {
    const year = /year|date|month/i.test(d.x) && x0 > 1000;
    const s = nice((x1 - x0) / 4, false);
    const cols = log ? [0.3, 1, 3, 10, 30, 100, 300].map(Math.log10).filter((v) => v >= x0 && v <= x1) : Array.from({ length: 12 }, (_, i) => (Math.ceil(x0 / s - 1e-6) + i) * s).filter((v) => v <= x1 + s * 1e-6);
    for (const v of cols) {
      const x = px(v);
      g.textAlign = x < L + 14 ? "left" : x > w - R - 14 ? "right" : "center";
      g.fillText(log ? tick(10 ** v, false) : tick(Number(v.toPrecision(10)), year), x, h - 6);
    }
  } else {
    const names = d.series[0]?.x ?? [];
    const room = Math.max(1, Math.ceil((names.length * 78) / (w - L - R)));
    names.forEach((t, i) => {
      if (i % room) return;
      g.textAlign = "center";
      const s = String(t);
      g.fillText(s.length > 13 ? `${s.slice(0, 12)}…` : s, px(i), h - 6);
    });
  }
  d.series.forEach((s, n) => {
    g.fillStyle = g.strokeStyle = d.series.length === 1 ? ink : col(`--theme-data-${(n % 6) + 1}`) || ink;
    const at = (i: number) => px(num ? lx(Number(s.x[i])) : i);
    if (d.kind === "line") {
      g.lineWidth = s.x.length > 300 ? 1.2 : 2;
      g.lineJoin = "round";
      g.beginPath();
      let up = true;
      s.y.forEach((y, i) => {
        if (y === null) up = true;
        else {
          if (up) g.moveTo(at(i), py(ly(y)));
          else g.lineTo(at(i), py(ly(y)));
          up = false;
        }
      });
      g.stroke();
      if (s.x.length < 14)
        s.y.forEach((y, i) => {
          if (y === null) return;
          g.beginPath();
          g.arc(at(i), py(ly(y)), 3.5, 0, 7);
          g.fill();
        });
    } else if (bars) {
      const slot = (w - L - R) / Math.max(1, s.x.length);
      const b = Math.max(1, Math.min(46, (slot * 0.78) / d.series.length));
      s.y.forEach((y, i) => {
        if (y === null) return;
        const z = py(log ? y0 : 0);
        const v = py(ly(y));
        g.fillRect(at(i) - (b * d.series.length) / 2 + n * b, Math.min(v, z), b - (d.series.length > 1 ? 1 : 0), Math.max(1, Math.abs(z - v)));
      });
    } else {
      const many = s.x.length;
      const r = many > 900 ? 1.1 : many > 200 ? 1.6 : 3.5;
      g.globalAlpha = many > 200 ? 0.75 : 0.95;
      s.y.forEach((y, i) => {
        if (y === null) return;
        g.beginPath();
        g.arc(at(i), py(ly(y)), r, 0, 7);
        g.fill();
      });
      g.globalAlpha = 1;
    }
  });
  if (at) {
    g.strokeStyle = ink;
    g.lineWidth = 2;
    g.beginPath();
    g.arc(at[0], at[1], 6, 0, 7);
    g.stroke();
  }
  return { px: (v) => px(num ? lx(v) : v), py: (v) => py(ly(v)) };
}

export function StudyChart({ chart }: { chart: Data }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const say = useRef<HTMLParagraphElement>(null);
  const [open, setOpen] = useState(false);
  const num = useMemo(() => chart.series.every((s) => s.x.every((x) => typeof x === "number")), [chart]);
  useEffect(() => {
    const c = canvas.current;
    if (!c) return;
    let frame = draw(c, chart, num, null);
    const again = () => {
      frame = draw(c, chart, num, null);
    };
    const size = new ResizeObserver(again);
    size.observe(c);
    // The colours follow the theme.
    const theme = new MutationObserver(again);
    theme.observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme", "class"] });
    const tell = (t: string) => {
      if (say.current) say.current.textContent = t;
    };
    const move = (e: PointerEvent) => {
      if (!frame) return;
      const box = c.getBoundingClientRect();
      const [mx, my] = [e.clientX - box.left, e.clientY - box.top];
      let best: { n: number; i: number; x: number; y: number; far: number } | null = null;
      chart.series.forEach((s, n) =>
        s.y.forEach((y, i) => {
          if (y === null) return;
          const x = frame!.px(num ? Number(s.x[i]) : i);
          const v = frame!.py(y);
          const far = (x - mx) ** 2 + ((v - my) * (chart.kind === "line" ? 0.3 : 1)) ** 2 * (chart.kind === "bar" || chart.kind === "hist" ? 0.02 : 1);
          if (!best || far < best.far) best = { n, i, x, y: v, far };
        }),
      );
      const b = best as { n: number; i: number; x: number; y: number; far: number } | null;
      if (!b || b.far > 3600) {
        leave();
        return;
      }
      const s = chart.series[b.n]!;
      const x = s.x[b.i]!;
      frame = draw(c, chart, num, [b.x, b.y]);
      tell(`${chart.series.length > 1 ? `${s.name}: ` : ""}${f(s.y[b.i]!, 4)} at ${typeof x === "number" ? (x > 1800 && x < 2100 ? Math.round(x) : f(x)) : x}`);
    };
    const leave = () => {
      frame = draw(c, chart, num, null);
      tell("");
    };
    c.addEventListener("pointermove", move);
    c.addEventListener("pointerleave", leave);
    return () => {
      size.disconnect();
      theme.disconnect();
      c.removeEventListener("pointermove", move);
      c.removeEventListener("pointerleave", leave);
    };
  }, [chart, num]);
  return (
    <figure className="v-plot">
      <figcaption>
        <h3 className="v-h3">{chart.title}</h3>
        <p className="v-small v-faint">
          {chart.y}
          {chart.x ? `, by ${chart.x}` : ""}
        </p>
        {chart.series.length > 1 ? (
          <ul className="v-key">
            {chart.series.map((s, i) => (
              <li key={s.name}>
                <svg viewBox="0 0 12 12" aria-hidden="true">
                  <circle className={`k${(i % 6) + 1}`} cx="6" cy="6" r="5" />
                </svg>
                {s.name}
              </li>
            ))}
          </ul>
        ) : null}
      </figcaption>
      <canvas ref={canvas} role="img" aria-label={`${chart.title}. The values are in the table below the chart.`} />
      <p ref={say} className="v-plot__say v-small" aria-hidden="true" />
      <details onToggle={(e) => setOpen(e.currentTarget.open)}>
        <summary className="v-small">Table of values</summary>
        {open ? (
          <div className="v-tbl v-plot__values" tabIndex={0} role="region" aria-label={`Values: ${chart.title}`}>
            <table>
              <thead>
                <tr>
                  <th scope="col">Series</th>
                  <th scope="col">{chart.x || "At"}</th>
                  <th scope="col" className="is-num">
                    {chart.y || "Value"}
                  </th>
                </tr>
              </thead>
              <tbody>
                {chart.series.flatMap((s) =>
                  s.x.map((x, i) => (
                    <tr key={`${s.name}-${i}`}>
                      <td>{s.name}</td>
                      <td>{x}</td>
                      <td className="is-num">{s.y[i] ?? "none"}</td>
                    </tr>
                  )),
                )}
              </tbody>
            </table>
          </div>
        ) : null}
      </details>
    </figure>
  );
}
