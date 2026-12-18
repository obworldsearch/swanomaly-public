// Signature components that hold no state and use no browser API (§16.8, ADR 0046): they render on the server and
// ship no JavaScript, so the page does not hydrate them (FQ-321). Stateful ones stay in cinema.tsx ("use client").
import type { ReactNode } from "react";

/** The relief filter of embossed seals; render once per page. */
export function EmbossDefs() {
  return (
    <svg width="0" height="0" aria-hidden="true" focusable="false" className="absolute">
      <filter id="swanomaly-emboss" x="-5%" y="-5%" width="110%" height="110%" colorInterpolationFilters="sRGB">
        <feGaussianBlur in="SourceAlpha" stdDeviation="1.6" result="blur" />
        <feSpecularLighting in="blur" surfaceScale="3.2" specularConstant="0.55" specularExponent="22" lightingColor="#fff3d6" result="spec">
          <feDistantLight azimuth="225" elevation="48" />
        </feSpecularLighting>
        <feComposite in="spec" in2="SourceAlpha" operator="in" result="specIn" />
        <feComposite in="SourceGraphic" in2="specIn" operator="arithmetic" k1="0" k2="1" k3="0.65" k4="0" />
      </filter>
    </svg>
  );
}

/** "1 in 2^k attempts" in human form for k ≤ 40, else in powers. */
export function oneInHuman(bits: number): string {
  if (bits <= 40) return `1 in ${(2n ** BigInt(Math.max(0, Math.round(bits)))).toLocaleString("en-US")} attempts`;
  return `1 in 2^${Math.round(bits)} attempts`;
}

/** Hundredths of a bit from the API's "12.00" text, without floating point. */
const hundredths = (bits: string) => {
  const m = /^(-?)(\d+)(?:\.(\d{1,2}))?$/.exec(bits.trim());
  if (!m) return 0;
  const v = Number(m[2]) * 100 + Number((m[3] ?? "0").padEnd(2, "0"));
  return m[1] ? -v : v;
};

/** Rarity Ladder (§16.8): rungs of rarity, the current difficulty in signal, past blocks as marks. */
export function RarityLadder({ current, marks = [], span = 4 }: { current: string; marks?: string[]; span?: number }) {
  const cur = Math.floor(hundredths(current) / 100);
  const marked = new Set(marks.map((m) => Math.floor(hundredths(m) / 100)));
  const rungs = Array.from({ length: span * 2 + 1 }, (_, i) => cur - span + i).filter((k) => k >= 0);
  return (
    <ol className="ladder" aria-label={`Rarity ladder, current difficulty ${current} bits`}>
      {rungs.map((k) => (
        <li key={k} className={`rung ${k === cur ? "current" : marked.has(k) ? "mark" : ""}`} aria-current={k === cur ? "step" : undefined}>
          <span>{k} bits</span>
          <span>{oneInHuman(k)}</span>
        </li>
      ))}
    </ol>
  );
}

/** Status Wax chip (§16.8): a wax mark with its label. */
export function WaxChip({ tone, children }: { tone: "ok" | "warn" | "bad" | "live" | "neutral"; children: ReactNode }) {
  return <span className={`wax-chip ${tone === "neutral" ? "" : tone}`}>{children}</span>;
}

/** A deterministic decorative star field that drifts slowly (§16.7). */
export function StarField({ seed = 7, count = 140 }: { seed?: number; count?: number }) {
  const stars = (() => {
    let s = seed >>> 0;
    const next = () => ((s = (Math.imul(s, 1664525) + 1013904223) >>> 0) / 2 ** 32);
    return Array.from({ length: count }, () => ({ x: next() * 100, y: next() * 100, r: 0.15 + next() * 0.55, o: 0.25 + next() * 0.6 }));
  })();
  return (
    <svg className="star-field drift" viewBox="0 0 100 100" preserveAspectRatio="xMidYMid slice" aria-hidden="true">
      {stars.map((st, i) => (
        <circle key={i} cx={st.x} cy={st.y} r={st.r / 4} fill="currentColor" opacity={st.o} />
      ))}
    </svg>
  );
}



const ICONS: Record<string, ReactNode> = {
  envelope: (
    <>
      <rect x="3" y="5.5" width="18" height="13" rx="1.5" />
      <path d="M3.5 6.5 12 13l8.5-6.5" />
      <circle cx="12" cy="13" r="2.2" />
    </>
  ),
  seal: (
    <>
      <path d="M12 3.2c1.4 0 1.9 1.3 3.2 1.6 1.4.3 2.6-.5 3.5.5.9 1 .1 2.2.4 3.5.3 1.3 1.6 1.8 1.6 3.2s-1.3 1.9-1.6 3.2c-.3 1.3.5 2.5-.4 3.5-.9 1-2.1.2-3.5.5-1.3.3-1.8 1.6-3.2 1.6s-1.9-1.3-3.2-1.6c-1.4-.3-2.6.5-3.5-.5-.9-1-.1-2.2-.4-3.5C3.2 13.9 1.9 13.4 1.9 12s1.3-1.9 1.6-3.2c.3-1.3-.5-2.5.4-3.5.9-1 2.1-.2 3.5-.5C8.1 4.5 8.6 3.2 12 3.2Z" />
      <circle cx="12" cy="12" r="4.5" />
    </>
  ),
  compass: (
    <>
      <circle cx="12" cy="12" r="8.5" />
      <path d="m14.8 9.2-1.6 4-4 1.6 1.6-4z" />
      <path d="M12 2.5v2M12 19.5v2M2.5 12h2M19.5 12h2" />
    </>
  ),
  ledger: (
    <>
      <path d="M5 3.5h11.5L19 6v14.5H5z" />
      <path d="M8 8h8M8 11.5h8M8 15h5" />
    </>
  ),
  wallet: (
    <>
      <path d="M4 7.5h15a1.5 1.5 0 0 1 1.5 1.5v9A1.5 1.5 0 0 1 19 19.5H5A1.5 1.5 0 0 1 3.5 18V6A1.5 1.5 0 0 1 5 4.5h11" />
      <circle cx="16.5" cy="13.5" r="1.3" />
    </>
  ),
  rig: (
    <>
      <rect x="4" y="4" width="16" height="16" rx="1.5" />
      <rect x="8" y="8" width="8" height="8" />
      <path d="M8 2v2M12 2v2M16 2v2M8 20v2M12 20v2M16 20v2M2 8h2M2 12h2M2 16h2M20 8h2M20 12h2M20 16h2" />
    </>
  ),
  star: <path d="m12 3.5 2.3 5.3 5.7.5-4.3 3.8 1.3 5.6L12 15.8l-5 2.9 1.3-5.6L4 9.3l5.7-.5z" />,
  search: (
    <>
      <circle cx="10.5" cy="10.5" r="6" />
      <path d="m15 15 5.5 5.5" />
    </>
  ),
  gear: (
    <>
      <circle cx="12" cy="12" r="3" />
      <path d="M12 2.5v3M12 18.5v3M21.5 12h-3M5.5 12h-3M18.7 5.3l-2.1 2.1M7.4 16.6l-2.1 2.1M18.7 18.7l-2.1-2.1M7.4 7.4 5.3 5.3" />
    </>
  ),
  pulse: <path d="M2.5 12h4l2-5 3.5 10 2.5-7 1.5 2h5.5" />,
  scroll: (
    <>
      <path d="M7 4.5h11.5v13a2.5 2.5 0 0 1-2.5 2.5H6" />
      <path d="M7 4.5a2 2 0 0 0-2 2v11a2.5 2.5 0 0 0 5 0V17H18" />
      <path d="M10 8.5h5.5M10 12h5.5" />
    </>
  ),
};

/** Engraved 1.5 px line icons on a 24 px grid (§16.9). */
export function Icon({ name, label }: { name: keyof typeof ICONS | string; label?: string }) {
  return (
    <svg className="icon" viewBox="0 0 24 24" role={label ? "img" : undefined} aria-label={label} aria-hidden={label ? undefined : true}>
      {ICONS[name] ?? ICONS.star}
    </svg>
  );
}
