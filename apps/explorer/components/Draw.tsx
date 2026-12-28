"use client";
// A small drawing given as data. A client component so that the whole <svg> is rendered in one piece: drawn by a server component, a
// part can be streamed apart in a hidden <svg style="display:none">, and the page's CSP refuses inline styles.
import { createElement } from "react";

export type Shape = readonly [tag: "path" | "rect" | "line" | "circle", attributes: Readonly<Record<string, string | number>>];

/** Without a `label` the drawing is hidden from screen readers: its figure is then written next to it. */
export function Draw({ className, box, label, stretch = true, shapes }: { className?: string; box: string; label?: string; stretch?: boolean; shapes: readonly Shape[] }) {
  return (
    <svg className={className} viewBox={box} preserveAspectRatio={stretch ? "none" : undefined} {...(label ? { role: "img", "aria-label": label } : { "aria-hidden": true })}>
      {shapes.map(([tag, attributes], i) => createElement(tag, { key: i, ...attributes }))}
    </svg>
  );
}
