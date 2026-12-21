// A few outline glyphs the miner needs and the shared icon set does not have (play, pause, stop, graphics card, pulse).
// Same drawing rules as the shared set: 24 px grid, round caps and joins, 1.5 px stroke at every size.
import type { ReactNode } from "react";

const PATHS = {
  play: <path d="M8 5.5v13l10.5-6.5Z" />,
  pause: <path d="M8.5 5.5v13m7-13v13" />,
  stop: <rect x="6.5" y="6.5" width="11" height="11" rx="1.5" />,
  gpu: (
    <>
      <rect x="3" y="7" width="18" height="10" rx="2" />
      <circle cx="9.5" cy="12" r="2.4" />
      <path d="M15 10.5h3M15 13.5h3M6 17v2.5" />
    </>
  ),
  ai: (
    <>
      <circle cx="5" cy="7" r="1.8" />
      <circle cx="5" cy="17" r="1.8" />
      <circle cx="12" cy="12" r="2.2" />
      <circle cx="19" cy="8" r="1.8" />
      <circle cx="19" cy="16" r="1.8" />
      <path d="M6.7 7.7 10 11M6.7 16.3 10 13M14 11l3.3-2.4M14 13l3.3 2.4" />
    </>
  ),
  pulse: <path d="M3 12h3.5l2-5 3.5 11 2.5-8 1.5 2H21" />,
  grid: <path d="M4 4h6.5v6.5H4ZM13.5 4H20v6.5h-6.5ZM4 13.5h6.5V20H4ZM13.5 13.5H20V20h-6.5Z" />,
  seal: (
    <>
      <circle cx="12" cy="12" r="8" />
      <circle cx="12" cy="12" r="4.2" />
    </>
  ),
  coins: (
    <>
      <ellipse cx="12" cy="7" rx="7" ry="3" />
      <path d="M5 7v5c0 1.7 3.1 3 7 3s7-1.3 7-3V7M5 12v5c0 1.7 3.1 3 7 3s7-1.3 7-3v-5" />
    </>
  ),
  list: <path d="M8.5 6H20M8.5 12H20M8.5 18H20M4 6h.01M4 12h.01M4 18h.01" />,
  globe: (
    <>
      <circle cx="12" cy="12" r="9" />
      <path d="M3 12h18M12 3c2.6 2.6 3.9 5.6 3.9 9S14.6 18.4 12 21c-2.6-2.6-3.9-5.6-3.9-9S9.4 5.6 12 3Z" />
    </>
  ),
} satisfies Record<string, ReactNode>;

export type GlyphName = keyof typeof PATHS;

export function Glyph({ name, size = 16, className }: { name: GlyphName; size?: 16 | 20 | 24; className?: string }) {
  return (
    <svg
      className={className ? `swn-icon ${className}` : "swn-icon"}
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth={(1.5 * 24) / size}
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
      focusable="false"
    >
      {PATHS[name]}
    </svg>
  );
}
