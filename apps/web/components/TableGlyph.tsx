// One small drawing per launch table, in the colour of its family: what the table simulates, as a line drawing (rain under a cloud, a cyclone,
// the solar wind meeting the Earth's field, a flare and radio waves, a star with a flare, a price line that falls, a mass histogram with a bump).
// Drawn by hand and by arithmetic from fixed numbers, so they are the same on every machine; not data, and labelled as decoration for readers.
const f = (n: number) => Math.round(n * 10) / 10;

/** Two arms of a spiral around (48, 28): a cyclone seen from above. */
function spiral(): string {
  const arm = (phase: number) => {
    const pts: string[] = [];
    for (let i = 0; i <= 36; i++) {
      const a = phase + i * 0.2;
      const r = 3 + i * 0.55;
      pts.push(`${i === 0 ? "M" : "L"}${f(48 + r * Math.cos(a))} ${f(28 + r * 0.78 * Math.sin(a))}`);
    }
    return pts.join(" ");
  };
  return `${arm(0)} ${arm(Math.PI)}`;
}

/** The bars of a histogram that falls with the mass and has a bump: PHY-12 scans such a spectrum for the largest excess. */
function bars(): Array<{ x: number; h: number; bump: boolean }> {
  return Array.from({ length: 15 }, (_, i) => {
    const base = 30 * Math.exp(-i * 0.13) + 5;
    const bump = 20 * Math.exp(-(((i - 8) / 1.15) ** 2));
    return { x: 7 + i * 5.6, h: f(base + bump), bump: bump > 6 };
  });
}

const RAYS = Array.from({ length: 8 }, (_, i) => {
  const a = (Math.PI / 4) * i;
  return { x1: f(Math.cos(a) * 11), y1: f(Math.sin(a) * 11), x2: f(Math.cos(a) * 15), y2: f(Math.sin(a) * 15) };
});

function Glyph({ id }: { id: number }) {
  switch (id) {
    case 1003:
      return (
        <>
          <path d="M26 30 C16 30 15 19 24 17 C26 8 39 6 43 14 C49 8 61 12 59 21 C70 21 71 31 61 31 Z" />
          {[0, 1, 2, 3, 4].map((i) => (
            <path key={i} d={`M${24 + i * 10} 37 l-3 8`} />
          ))}
          {[0, 1, 2, 3].map((i) => (
            <path key={i} d={`M${29 + i * 10} 44 l-3 8`} opacity="0.55" />
          ))}
        </>
      );
    case 1004:
      return (
        <>
          <path d={spiral()} />
          <circle cx="48" cy="28" r="2.4" />
        </>
      );
    case 9001:
      return (
        <>
          <circle cx="12" cy="28" r="6" />
          <path d="M22 22 H40 M22 28 H44 M22 34 H40" strokeDasharray="3 3" />
          <path d="M60 8 C46 18 46 38 60 48" />
          <path d="M67 13 C57 21 57 35 67 43" opacity="0.6" />
          <circle cx="72" cy="28" r="5" />
          <path d="M78 22 C85 21 90 19 94 15 M78 34 C85 35 90 37 94 41" opacity="0.7" />
        </>
      );
    case 9004:
      return (
        <>
          <g transform="translate(22 17)">
            <circle r="6.5" />
            {RAYS.map((r, i) => (
              <path key={i} d={`M${r.x1} ${r.y1} L${r.x2} ${r.y2}`} />
            ))}
          </g>
          <path d="M2 54 Q48 34 94 54" />
          <path d="M44 41 a8 8 0 0 1 12 0 M39 37 a14 14 0 0 1 22 0 M34 33 a20 20 0 0 1 32 0" strokeDasharray="4 3" />
          <circle cx="50" cy="44.5" r="1.8" />
        </>
      );
    case 8006:
      return (
        <>
          <circle cx="36" cy="30" r="13" />
          {Array.from({ length: 6 }, (_, i) => {
            const a = (Math.PI / 3) * i + 0.3;
            return <path key={i} d={`M${f(36 + Math.cos(a) * 17)} ${f(30 + Math.sin(a) * 17)} L${f(36 + Math.cos(a) * 22)} ${f(30 + Math.sin(a) * 22)}`} opacity="0.55" />;
          })}
          <path d="M47 20 C62 4 84 12 80 30 C78 40 70 42 64 37" />
          <path d="M70 26 l7 -4" />
        </>
      );
    case 15001:
      return (
        <>
          <path d="M4 30 H92" strokeDasharray="2 4" opacity="0.5" />
          <path d="M4 30 L12 26 L20 32 L28 22 L36 28 L44 17 L52 23 L60 11 L67 40 L74 36 L82 47 L92 43" />
          <circle cx="60" cy="11" r="2.2" />
        </>
      );
    case 23012:
      return (
        <>
          {bars().map((b, i) => (
            <rect key={i} x={b.x} y={f(50 - b.h)} width="4.2" height={b.h} rx="0.8" className={b.bump ? "gl-bump" : undefined} />
          ))}
          <path d="M4 50.5 H92" />
        </>
      );
    case 8010:
      // A light curve with the dip of a transit: what SPA-10 looks at.
      return (
        <>
          <path d="M6 20 H34 C38 20 39 38 43 38 H53 C57 38 58 20 62 20 H90" />
          {[10, 17, 25, 70, 77, 84].map((x, i) => (
            <circle key={x} cx={x} cy={i % 2 ? 17 : 23} r="1" />
          ))}
          <path d="M6 48 H90" opacity="0.55" />
        </>
      );
    default:
      return <circle cx="48" cy="28" r="10" />;
  }
}

export function TableGlyph({ tableId, className }: { tableId: number; className?: string }) {
  return (
    <svg className={`glyph${className ? ` ${className}` : ""}`} viewBox="0 0 96 56" aria-hidden="true" focusable="false" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round">
      <Glyph id={tableId} />
    </svg>
  );
}
