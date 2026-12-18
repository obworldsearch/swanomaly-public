// The Swanomaly logo (brand/source and brand/symbol, ADR 0052; curve fitted to the export): the
// bell-curve symbol with the Signal dot — the anomaly — and the lowercase wordmark in Space Grotesk
// 600. The curve follows the text colour; the dot is the one Signal mark of the view.
// No inline styles: the apps' Content Security Policy allows only nonce'd styles, so sizes are
// fixed classes.

/** The symbol alone (decorative unless `title` is given). */
export function Symbol({ size = 28, title }: { size?: number; title?: string | undefined }) {
  return (
    <svg
      width={Math.round(size * 1.6)}
      height={size}
      viewBox="0 0 160 100"
      role={title ? "img" : undefined}
      aria-hidden={title ? undefined : true}
      aria-label={title}
      focusable="false"
    >
      <path
        d="M12.5 85.25C15.83 85.15 19.17 85 22.5 84.38C28.5 83.28 34.5 80.68 40.5 70.83C43.17 66.46 45.83 60.62 48.5 53.84C53.83 40.28 59.17 22.87 64.5 16.99C65.83 15.52 67.17 14.75 68.5 14.75C69.83 14.75 71.17 15.52 72.5 16.99C77.83 22.87 83.17 40.28 88.5 53.84C91.17 60.62 93.83 66.46 96.5 70.83C102.5 80.68 108.5 83.28 114.5 84.38C117.83 85 121.17 85.15 124.5 85.25"
        fill="none"
        stroke="currentColor"
        strokeWidth="11"
        strokeLinecap="round"
        strokeLinejoin="round"
      />
      <circle cx="141.5" cy="22.25" r="11" fill="var(--color-signal-500, #FF4A1C)" />
    </svg>
  );
}

const SIZES = {
  sm: { symbol: 20, word: "text-18", label: "text-12" },
  md: { symbol: 23, word: "text-22", label: "text-14" },
  lg: { symbol: 29, word: "text-28", label: "text-18" },
} as const;

/** Symbol and wordmark, with an optional product label (Explorer, Wallet). */
export function Logo({ label, size = "md" }: { label?: string | undefined; size?: keyof typeof SIZES }) {
  const s = SIZES[size];
  return (
    <span className="inline-flex items-center gap-8" role="img" aria-label={label ? `Swanomaly ${label}` : "Swanomaly"}>
      <Symbol size={s.symbol} />
      <span aria-hidden="true" className={`font-display font-semibold leading-none tracking-[-0.037em] ${s.word}`}>
        swanomaly
      </span>
      {label ? (
        <span aria-hidden="true" className={`leading-none text-text-secondary ${s.label}`}>
          {label}
        </span>
      ) : null}
    </span>
  );
}
