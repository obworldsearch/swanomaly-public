"use client";
// The drawing of a chart. A client component so that the whole <svg> is rendered in one piece: a long path drawn directly by a server
// component is streamed apart, in a hidden <svg style="display:none">, and the page's CSP refuses inline styles.
export function ChartPlot({ w, h, label, bars, area, line }: { w: number; h: number; label: string; bars?: string; area?: string; line?: string }) {
  return (
    <svg viewBox={`0 0 ${w} ${h}`} preserveAspectRatio="none" role="img" aria-label={label} className="ex-chart__svg">
      <path d={`M0 ${h * 0.25}H${w}M0 ${h * 0.5}H${w}M0 ${h * 0.75}H${w}`} className="ex-chart__grid" />
      <line x1="0" x2={w} y1={h - 0.5} y2={h - 0.5} className="ex-chart__floor" />
      {bars ? <path d={bars} className="ex-chart__bar" /> : null}
      {area ? <path d={area} className="ex-chart__area" /> : null}
      {line ? <path d={line} fill="none" vectorEffect="non-scaling-stroke" className="ex-chart__line" /> : null}
    </svg>
  );
}
