// The white paper (version 1.0). The text lives in docs/whitepaper/WHITEPAPER.md and is bundled through lib/whitepaper-text.ts.
import type { Metadata } from "next";

import { Markdown } from "@/components/Markdown";
import { parseMarkdown } from "@/lib/markdown";
import { WHITEPAPER_MD } from "@/lib/whitepaper-text";

export const metadata: Metadata = {
  title: "White paper",
  description: "The Swanomaly white paper: proof of work made of scientific simulations, accounts and security, tokenomics, governance, risks.",
};

const blocks = parseMarkdown(WHITEPAPER_MD);
const title = blocks.find((b) => b.kind === "heading" && b.level === 1);
const body = blocks.filter((b) => b !== title);
const contents = body.flatMap((b) => (b.kind === "heading" && b.level === 2 ? [b] : []));

export default function WhitePaper() {
  return (
    <article className="prose-page wp">
      <p className="meta">White paper, version 1.0, 28 December 2026. Read the risks in section 12 and the disclaimer in section 13.</p>
      <h1>{title && title.kind === "heading" ? title.inlines.map((r) => r.text).join("") : "White paper"}</h1>
      <nav aria-label="Contents">
        <ol className="wp-contents">
          {contents.map((h) => (
            <li key={h.id}>
              <a href={`#${h.id}`}>{h.inlines.map((r) => r.text).join("")}</a>
            </li>
          ))}
        </ol>
      </nav>
      <Markdown blocks={body} />
    </article>
  );
}
