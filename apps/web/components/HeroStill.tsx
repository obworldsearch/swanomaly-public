// The still image of the home page's scene, drawn on the server from the same numbers as the canvas
// (lib/scene.ts): eight clusters, one per science family, and the chain with the blocks the page holds.
// It is the whole hero when scripts are off, when the visitor asks for reduced motion, on a weak or
// battery-saving device, and before the canvas has loaded. Colours come from the family tokens through
// CSS classes (no inline style: the Content Security Policy forbids it), and every family is named.
import { GROUP_ORDER, GROUP_SHORT, STAGE, buildScene, chainX, groupOfTable, type GroupKey, type TablesByGroup, type Variant } from "@/lib/scene";

export interface StillBlock {
  height: number;
  tableId: number;
}

const esc = (s: string) => s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");
const fmt = (n: number) => Math.round(n * 10) / 10;

const DOT_SIZES = [2, 2.8, 3.6] as const;
const dotSize = (r: number) => (r * 0.8 < 1.15 ? DOT_SIZES[0] : r * 0.8 < 1.5 ? DOT_SIZES[1] : DOT_SIZES[2]);

/**
 * One shape of the still image, as markup. It is built as a string on purpose: the stage is large, and as React elements the
 * streamed page splits it into pieces that arrive inside hidden containers carrying an inline style, which the Content Security
 * Policy refuses. A string is one piece. Every value is a number or a fixed label, so nothing needs more than basic escaping.
 */
function stillVariant(variant: Variant, tables: TablesByGroup, chain: readonly StillBlock[], recorded: boolean): string {
  const scene = buildScene(variant, tables);
  const { w, h } = STAGE[variant];
  const c = scene.chain;
  const size = c.gap * 0.17 + 1.5;
  const head = chain[0];
  const out: string[] = [`<svg class="still still-${variant}" viewBox="0 0 ${w} ${h}" aria-hidden="true" focusable="false" overflow="visible">`];
  if (scene.links.length) {
    out.push(`<path class="still-links" d="${scene.links.map((l) => `M${fmt(l.x1)} ${fmt(l.y1)}L${fmt(l.x2)} ${fmt(l.y2)}`).join("")}" fill="none" stroke="currentColor" stroke-width="1" stroke-dasharray="2 7" stroke-linecap="round" opacity="0.5"/>`);
  }
  for (const cl of scene.clusters) {
    out.push(`<g class="fam fam-${cl.group}"><g${cl.active ? "" : ' class="is-dim"'}>`);
    const edges = cl.edges.map(([a, b]) => `M${fmt(cl.stars[a]!.x)} ${fmt(cl.stars[a]!.y)}L${fmt(cl.stars[b]!.x)} ${fmt(cl.stars[b]!.y)}`).join("");
    out.push(`<path d="${edges}" fill="none" stroke="currentColor" stroke-width="0.9" opacity="0.3"/>`);
    // Field stars are the dots of round-capped paths, in three sizes.
    for (const d of DOT_SIZES) {
      const dots = cl.stars.filter((s) => !s.table && dotSize(s.r) === d);
      if (dots.length) out.push(`<path d="${dots.map((s) => `M${fmt(s.x)} ${fmt(s.y)}h0`).join("")}" fill="none" stroke="currentColor" stroke-width="${d}" stroke-linecap="round" opacity="0.75"/>`);
    }
    for (const s of cl.stars) {
      if (!s.table) continue;
      const at = `cx="${fmt(s.x)}" cy="${fmt(s.y)}"`;
      out.push(`<g><circle ${at} r="15" fill="currentColor" opacity="0.18"/><circle ${at} r="7" fill="currentColor" opacity="0.4"/><circle ${at} r="3.4" class="still-core"/></g>`);
    }
    out.push("</g>");
    const label = cl.active ? GROUP_SHORT[cl.group].toUpperCase() : `${GROUP_SHORT[cl.group].toUpperCase()} \u00b7 PREPARED`;
    out.push(`<text class="still-label${cl.active ? "" : " is-quiet"}" x="${fmt(cl.cx)}" y="${fmt(cl.cy + cl.radius + 28)}" text-anchor="middle">${esc(label)}</text></g>`);
  }
  out.push(`<g class="still-chain"><line x1="${fmt(-w * 0.6)}" y1="${c.y}" x2="${fmt(chainX(c, -1) - 14)}" y2="${c.y}" stroke="currentColor" opacity="0.35" stroke-width="1.4"/>`);
  chain.forEach((b, i) => {
    const g: GroupKey | null = groupOfTable(b.tableId);
    const x = chainX(c, i);
    const s = i === 0 ? size * 1.5 : size;
    out.push(`<g class="${g ? `fam fam-${g}` : "fam fam-none"}" opacity="${fmt(Math.max(0.2, 1 - i * 0.07))}">`);
    if (i === 0) out.push(`<circle cx="${fmt(x)}" cy="${c.y}" r="${fmt(s * 2.4)}" fill="currentColor" opacity="0.2"/>`);
    out.push(`<rect x="${fmt(x - s / 2)}" y="${fmt(c.y - s / 2)}" width="${fmt(s)}" height="${fmt(s)}" rx="2.5" class="still-block" stroke="currentColor" stroke-width="2"/></g>`);
  });
  out.push(`<circle cx="${fmt(chainX(c, -1))}" cy="${c.y}" r="${fmt(size * 1.05)}" class="still-ghost" fill="none" stroke-width="1.6" stroke-dasharray="3 5"/>`);
  out.push(`<text class="still-caption" x="${fmt(chainX(c, -1))}" y="${fmt(c.y - size * 2.6)}" text-anchor="middle">NEXT BLOCK</text>`);
  if (head) out.push(`<text class="still-caption is-strong" x="${fmt(chainX(c, 0))}" y="${fmt(c.y + size * 2.6 + 14)}" text-anchor="middle">${recorded ? "RECORDED " : ""}BLOCK ${head.height.toLocaleString("en-US")}</text>`);
  out.push("</g></svg>");
  return out.join("");
}

/** The stage: the still image in its wide and tall shapes (the stylesheet shows the one that fits), and the slot the canvas takes over. */
export function HeroStill({ tables, chain, recorded }: { tables: TablesByGroup; chain: readonly StillBlock[]; recorded: boolean }) {
  const names = GROUP_ORDER.map((g) => GROUP_SHORT[g]).join(", ");
  const markup = stillVariant("wide", tables, chain, recorded) + stillVariant("tall", tables, chain, recorded);
  return (
    <div
      className="hero-stage"
      data-stage=""
      role="img"
      aria-label={`The chain as light: eight clusters of stars, one for each science family (${names}), and the blocks of the chain along the bottom. Every new block leaves the table that was drawn and joins the chain.`}
      dangerouslySetInnerHTML={{ __html: markup }}
    />
  );
}
