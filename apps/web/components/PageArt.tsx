// The small star-field behind a page's title: the home page's visual language (families as colours, the single
// signal point) at a quiet scale. Drawn on the server from a seed, as one string (the Content Security Policy refuses
// the inline styles React's streaming would put around a large SVG), so it costs no script and the same seed
// always draws the same sky. Decorative: hidden from assistive technology.
import { GROUP_ORDER, mulberry32, type GroupKey } from "@/lib/scene";

const W = 640;
const H = 420;

interface Dot {
  x: number;
  y: number;
  r: number;
  g: GroupKey;
}

const fmt = (n: number) => Math.round(n * 10) / 10;

/** The dots and the faint lines joining each to its nearest neighbours: pure, so a test can check it. */
export function skyOf(seed: number, count = 44): { dots: Dot[]; links: Array<[number, number]>; anomaly: { x: number; y: number } } {
  const rand = mulberry32(seed * 7919 + 13);
  const dots: Dot[] = [];
  for (let i = 0; i < count; i++) {
    // Denser to the right and the top, where the title is not.
    const x = W * (0.26 + 0.74 * Math.sqrt(rand()));
    const y = H * (0.06 + 0.88 * rand());
    dots.push({ x, y, r: 1.2 + rand() * rand() * 3.4, g: GROUP_ORDER[Math.floor(rand() * GROUP_ORDER.length)]! });
  }
  const links: Array<[number, number]> = [];
  const seen = new Set<string>();
  dots.forEach((d, i) => {
    const near = dots
      .map((o, j) => ({ j, k: (o.x - d.x) ** 2 + (o.y - d.y) ** 2 }))
      .filter((o) => o.j !== i && o.k < 150 ** 2)
      .sort((p, q) => p.k - q.k)
      .slice(0, 2);
    for (const { j } of near) {
      const key = i < j ? `${i}-${j}` : `${j}-${i}`;
      if (!seen.has(key)) {
        seen.add(key);
        links.push([i, j]);
      }
    }
  });
  const a = dots[Math.floor(rand() * dots.length)]!;
  return { dots, links, anomaly: { x: a.x, y: a.y } };
}

function markup(seed: number, full = false): string {
  const { dots, links, anomaly } = skyOf(seed);
  const out: string[] = [`<svg class="pa-svg" viewBox="0 0 ${W} ${H}"${full ? " preserveAspectRatio=\"xMidYMid slice\"" : ""} aria-hidden="true" focusable="false">`];
  out.push(`<path d="${links.map(([a, b]) => `M${fmt(dots[a]!.x)} ${fmt(dots[a]!.y)}L${fmt(dots[b]!.x)} ${fmt(dots[b]!.y)}`).join("")}" fill="none" stroke="currentColor" stroke-width="0.9" opacity="0.22"/>`);
  for (const g of GROUP_ORDER) {
    const mine = dots.filter((d) => d.g === g);
    if (!mine.length) continue;
    out.push(`<g class="fam fam-${g}">${mine.map((d) => `<circle cx="${fmt(d.x)}" cy="${fmt(d.y)}" r="${fmt(d.r)}" fill="currentColor" opacity="${d.r > 3 ? 0.95 : 0.7}"/>`).join("")}</g>`);
  }
  out.push(`<g class="pa-anomaly"><circle cx="${fmt(anomaly.x)}" cy="${fmt(anomaly.y)}" r="15" fill="none" stroke-width="1.3" stroke-dasharray="2.5 4"/><circle cx="${fmt(anomaly.x)}" cy="${fmt(anomaly.y)}" r="4.2"/></g>`);
  out.push("</svg>");
  return out.join("");
}

/** `full` spreads the sky over its whole container (the story’s parallax layers) instead of tucking it right of a title. */
export function PageArt({ seed, full = false, className = "" }: { seed: number; full?: boolean; className?: string }) {
  return <div className={`pa${full ? " pa-full" : ""}${className ? ` ${className}` : ""}`} aria-hidden="true" dangerouslySetInnerHTML={{ __html: markup(seed, full) }} />;
}
