"use client";
// The drawings of the discovery page.
// Client components so that each <svg> is rendered in one piece: drawn by a server component, a part can be streamed apart in a hidden
// <svg style="display:none">, and the page's CSP refuses inline styles.
import { CRITERIA } from "./content.ts";

/** Same digits on the server and in every browser. */
const fixed = (v: number) => Math.round(v * 100) / 100;

/** A field of faint dots with one ring: rare outcomes are everywhere, and one of them is only a candidate. Decorative. */
export function Field() {
  const dots = Array.from({ length: 110 }, (_, i) => {
    // A fixed scatter (no random call), so server and browser draw the same picture.
    const a = Math.sin(i * 12.9898 + 4.1) * 43758.5453;
    const b = Math.sin(i * 78.233 + 1.7) * 24634.6345;
    return { x: fixed((a - Math.floor(a)) * 1000), y: fixed((b - Math.floor(b)) * 400), k: i % 7 };
  });
  return (
    <svg className="dsc-field" viewBox="0 0 1000 400" aria-hidden="true" focusable="false" preserveAspectRatio="xMaxYMid slice">
      {dots.map((d, i) => (
        <circle key={i} className="dsc-field__dot" data-k={d.k} cx={d.x} cy={d.y} r={d.k === 0 ? 3.2 : 2} />
      ))}
      <circle className="dsc-field__ring" cx="880" cy="300" r="22" />
      <circle className="dsc-field__core" cx="880" cy="300" r="4.5" />
    </svg>
  );
}

export function RungArt({ kind }: { kind: "score" | "candidate" | "discovery" }) {
  if (kind === "score")
    return (
      <svg viewBox="0 0 96 56" aria-hidden="true" focusable="false" className="dsc-art">
        <rect className="dsc-art__a" x="8" y="30" width="14" height="20" rx="2" />
        <rect className="dsc-art__a" x="30" y="22" width="14" height="28" rx="2" />
        <rect className="dsc-art__a" x="52" y="34" width="14" height="16" rx="2" />
        <line className="dsc-art__line" x1="4" x2="92" y1="26" y2="26" />
      </svg>
    );
  if (kind === "candidate")
    return (
      <svg viewBox="0 0 96 56" aria-hidden="true" focusable="false" className="dsc-art">
        {[[10, 14], [24, 40], [34, 20], [46, 44], [58, 12], [70, 36], [82, 22], [18, 28], [64, 48]].map(([x, y], i) => (
          <circle key={i} className="dsc-art__a" cx={x} cy={y} r="3" />
        ))}
        <circle className="dsc-art__ring" cx="58" cy="12" r="8" />
      </svg>
    );
  return (
    <svg viewBox="0 0 96 56" aria-hidden="true" focusable="false" className="dsc-art">
      <circle className="dsc-art__seal" cx="48" cy="28" r="22" />
      {[0, 1, 2, 3].map((i) => (
        <circle key={i} className="dsc-art__b" cx={fixed(48 + 22 * Math.cos((i * Math.PI) / 2 + Math.PI / 4))} cy={fixed(28 + 22 * Math.sin((i * Math.PI) / 2 + Math.PI / 4))} r="3.2" />
      ))}
      <path className="dsc-art__tick" d="m40 28.5 5.5 5.5L57 22" />
    </svg>
  );
}

/** The empty ledger, drawn as an open vault: four empty slots for the four proofs and an empty seal for the signature. */
export function Vault() {
  const slot = (i: number) => {
    const a = (i * Math.PI) / 2 + Math.PI / 4;
    return { x: fixed(160 + 108 * Math.cos(a)), y: fixed(160 + 108 * Math.sin(a)), letter: CRITERIA[i]!.letter };
  };
  return (
    <svg className="dsc-vault" viewBox="0 0 320 320" aria-hidden="true" focusable="false">
      <circle className="dsc-vault__outer" cx="160" cy="160" r="148" />
      <circle className="dsc-vault__inner" cx="160" cy="160" r="108" />
      {[0, 1, 2, 3].map((i) => {
        const s = slot(i);
        return (
          <g key={i} className="dsc-vault__slot">
            <line x1="160" y1="160" x2={s.x} y2={s.y} />
            <circle cx={s.x} cy={s.y} r="26" />
            <text x={s.x} y={s.y + 6} textAnchor="middle">
              {s.letter}
            </text>
          </g>
        );
      })}
      <path className="dsc-vault__seal" d="M160 118 197 139v42L160 202 123 181v-42Z" />
      <g className="dsc-vault__lock">
        <rect x="150" y="155" width="20" height="16" rx="3" />
        <path d="M154 155v-5a6 6 0 0 1 12 0v5" />
      </g>
    </svg>
  );
}
