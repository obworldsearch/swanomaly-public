// Renders the blocks of lib/markdown.ts as React elements. Text only reaches the page as React text nodes, never as markup.
import type { ReactNode } from "react";

import type { Block, Inline } from "@/lib/markdown";

function runs(inlines: Inline[]): ReactNode {
  return inlines.map((r, i) => {
    if (r.kind === "strong") return <strong key={i}>{r.text}</strong>;
    if (r.kind === "em") return <em key={i}>{r.text}</em>;
    if (r.kind === "code") return <code key={i}>{r.text}</code>;
    return r.text;
  });
}

export function Markdown({ blocks }: { blocks: Block[] }) {
  return (
    <>
      {blocks.map((b, i) => {
        switch (b.kind) {
          case "heading": {
            if (b.level <= 2) return <h2 key={i} id={b.id}>{runs(b.inlines)}</h2>;
            if (b.level === 3) return <h3 key={i} id={b.id}>{runs(b.inlines)}</h3>;
            return <h4 key={i} id={b.id}>{runs(b.inlines)}</h4>;
          }
          case "paragraph":
            return <p key={i}>{runs(b.inlines)}</p>;
          case "rule":
            return <hr key={i} />;
          case "list": {
            const items = b.items.map((it, j) => <li key={j}>{runs(it)}</li>);
            return b.ordered ? <ol key={i}>{items}</ol> : <ul key={i}>{items}</ul>;
          }
          case "table":
            return (
              <div key={i} className="wp-table" tabIndex={0} role="group" aria-label="Table, scrolls sideways on a small screen">
                <table>
                  <thead>
                    <tr>{b.head.map((c, j) => <th key={j}>{runs(c)}</th>)}</tr>
                  </thead>
                  <tbody>
                    {b.rows.map((row, r) => (
                      <tr key={r}>{row.map((c, j) => <td key={j}>{runs(c)}</td>)}</tr>
                    ))}
                  </tbody>
                </table>
              </div>
            );
        }
      })}
    </>
  );
}
