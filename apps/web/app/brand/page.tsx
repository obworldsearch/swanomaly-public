// Media kit: the logos, the colours and the words to describe the project, for articles, listings and tools.
import type { Metadata } from "next";
import Link from "next/link";

import { Code, Facts, Page, PageHero, Section } from "@/components/blocks";
import { contact } from "@/lib/contact";
import { MINED, SOURCE_URL, companion, siteOrigin } from "@/lib/site";

export const metadata: Metadata = { title: "Media kit", description: "Swanomaly logos, the SWNM coin icon, colours and short descriptions, ready to use." };
export const dynamic = "force-dynamic";

const LOGOS: ReadonlyArray<{ title: string; show: string; on: "ink" | "paper"; files: readonly string[] }> = [
  { title: "Logo, for dark backgrounds", show: "swanomaly-logo-on-ink.svg", on: "ink", files: ["swanomaly-logo-on-ink.svg", "swanomaly-logo-on-ink-2x.png"] },
  { title: "Logo, for light backgrounds", show: "swanomaly-logo-on-paper.svg", on: "paper", files: ["swanomaly-logo-on-paper.svg", "swanomaly-logo-on-paper-2x.png"] },
  { title: "Coin icon, SWNM", show: "swnm-token.svg", on: "ink", files: ["swnm-token.svg", "swnm-token-256.png", "swnm-token-512.png"] },
  { title: "Symbol", show: "swanomaly-symbol-on-ink.svg", on: "ink", files: ["swanomaly-symbol-on-ink.svg", "swanomaly-symbol-on-paper.svg"] },
];

const COLOURS: ReadonlyArray<readonly [string, string, string]> = [
  ["ink", "Ink", "#0B0B0F"],
  ["paper", "Paper", "#F6F5F1"],
  ["graphite", "Graphite", "#5B5F6B"],
  ["signal", "Signal", "#FF4A1C"],
];

const SHORT = "Swanomaly is a proof-of-work blockchain whose miners run scientific simulations of rare events.";

export default function Brand() {
  const c = contact();
  const long = `${SHORT} For each block, the chain draws one of ${MINED} simulations, from tropical cyclones to stellar superflares. Every full node runs the winning simulation again before it accepts the block, and each block gives a lesson to a small AI trained on real public data. The coin, SWNM, is capped at 20,000,000 and is created by mining. The mainnet has been running since 27 December 2026 and the source code is public.`;
  return (
    <Page>
      <PageHero title="Logos, colours and words" lead="Everything needed to write about Swanomaly or to list SWNM. Free to use to refer to the project." />
      <Section id="logos" title="Logos" wide>
        <ul className="media" role="list">
          {LOGOS.map((l) => (
            <li key={l.title}>
              <div className={`media-show is-${l.on}`}>
                {/* eslint-disable-next-line @next/next/no-img-element */}
                <img src={`/brand/files/${l.show}`} alt="" />
              </div>
              <h3 className="v-h3">{l.title}</h3>
              <p className="media-files">
                {l.files.map((f) => (
                  <a key={f} className="v-link" href={`/brand/files/${f}`} download={f} aria-label={`Download ${f}`}>
                    {f.endsWith(".svg") ? (f.includes("on-paper") && l.on === "ink" ? "SVG, light" : "SVG") : f.includes("256") ? "PNG 256" : f.includes("512") ? "PNG 512" : "PNG"}
                  </a>
                ))}
              </p>
            </li>
          ))}
        </ul>
        <p className="text-14">Keep clear space around the logo. Do not redraw it, recolour it or add effects, and do not use it to suggest that the project endorses you.</p>
      </Section>
      <Section id="colours" title="Colours">
        <ul className="swatches" role="list">
          {COLOURS.map(([id, name, hex]) => (
            <li key={id}>
              <span className={`swatch is-${id}`} aria-hidden="true" />
              <strong>{name}</strong>
              <code>{hex}</code>
            </li>
          ))}
        </ul>
        <p className="text-14">Titles are set in Space Grotesk, text in Inter, figures in JetBrains Mono.</p>
      </Section>
      <Section id="words" title="Words">
        <Code label="In one sentence" copyLabel="the short description" wrap>
          {SHORT}
        </Code>
        <Code label="In one paragraph" copyLabel="the long description" wrap>
          {long}
        </Code>
        <p className="text-14">Please do not call a simulated event a forecast or a discovery: neither is claimed.</p>
      </Section>
      <Section id="facts" title="Facts">
        <Facts
          items={[
            ["Name and ticker", "Swanomaly, SWNM"],
            ["Tagline", "Find the anomaly."],
            ["Website", siteOrigin().replace("https://", "")],
            ["Explorer", <a key="e" href={companion("explorer")}>{companion("explorer").replace("https://", "")}</a>],
            ["Source code", <a key="s" href={SOURCE_URL} rel="noopener noreferrer">{SOURCE_URL.replace("https://", "")}</a>],
            ...(c.x ? [["News", <a key="x" href={c.x} rel="noopener noreferrer">{c.x.replace("https://", "")}</a>] as const] : []),
            ...(c.discord ? [["Community", <a key="d" href={c.discord} rel="noopener noreferrer">{c.discord.replace("https://", "")}</a>] as const] : []),
            ["To list SWNM", <Link key="l" href="/exchanges">Page for exchanges and data sites</Link>],
          ]}
        />
      </Section>
    </Page>
  );
}
