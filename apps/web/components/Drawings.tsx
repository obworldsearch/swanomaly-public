"use client";
// Small drawings of the site.
// Client components so that each <svg> is rendered in one piece: drawn by a server component, a part can be streamed apart in a hidden
// <svg style="display:none">, and the page's CSP refuses inline styles.

/** The speed of a processor and of a graphics card, side by side. */
export function Bars({ cpu, gpu }: { cpu: number; gpu: number | null }) {
  const top = Math.max(cpu, gpu ?? 0);
  const w = (v: number) => Math.max(1.5, (v / top) * 100);
  return (
    <svg className="bars" viewBox="0 0 100 14" preserveAspectRatio="none" aria-hidden="true" focusable="false">
      <rect className="bar-cpu" x="0" y="0" width={w(cpu)} height="5.5" rx="1.5" />
      {gpu !== null ? <rect className="bar-gpu" x="0" y="8" width={w(gpu)} height="5.5" rx="1.5" /> : null}
    </svg>
  );
}

/** A skill around the constant guess. */
export function Meter({ label, skill, half }: { label: string; skill: number | null; half: number }) {
  return (
    <svg className="meter" viewBox="0 0 200 22" role="img" aria-label={label} focusable="false">
      <rect className={skill === null ? "meter-track is-empty" : "meter-track"} x="2" y="8" width="196" height="6" rx="3" />
      <line className="meter-zero" x1="100" y1="3" x2="100" y2="19" />
      {skill !== null ? <rect className={`meter-fill ${skill > 0 ? "is-better" : "is-worse"}`} x={skill >= 0 ? 100 : 100 - half * 2} y="7" width={Math.max(2, half * 2)} height="8" rx="3" /> : null}
    </svg>
  );
}

/** The mark before the state of a model: a tick, a dash or a dashed ring. */
export function Mark({ phase }: { phase: "unknown" | "waiting" | "open" | "closed" }) {
  return (
    <svg viewBox="0 0 16 16" width="14" height="14" aria-hidden="true" focusable="false">
      {phase === "closed" ? (
        <path d="M3 8.5 6.5 12 13 4.5" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" />
      ) : phase === "unknown" ? (
        <path d="M3 8h10" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" />
      ) : (
        <circle cx="8" cy="8" r="4.5" fill="none" stroke="currentColor" strokeWidth="1.6" strokeDasharray="2.2 2.4" />
      )}
    </svg>
  );
}

/** The staircase of the halving: one bar per era, the first at full height. */
export function Halving({ eras, initial }: { eras: readonly { era: number; subsidy: number }[]; initial: number }) {
  const W = 600;
  const H = 170;
  const top = 26;
  const gap = 12;
  const bw = (W - gap * (eras.length - 1)) / eras.length;
  return (
    <svg className="halving" viewBox={`0 0 ${W} ${H + top + 34}`} role="img" aria-label={`Subsidy per block by era: ${eras.map((e) => `era ${e.era}, ${e.subsidy} SWNM`).join("; ")}.`} focusable="false">
      {eras.map((e, i) => {
        const h = (e.subsidy / initial) * H;
        const x = i * (bw + gap);
        return (
          <g key={e.era}>
            <rect className="hv-bar" x={x} y={top + H - h} width={bw} height={h} rx="4" />
            <text className="hv-val" x={x + bw / 2} y={top + H - h - 8} textAnchor="middle">
              {e.subsidy}
            </text>
            <text className="hv-lab" x={x + bw / 2} y={top + H + 22} textAnchor="middle">
              Era {e.era}
            </text>
          </g>
        );
      })}
      <line className="hv-axis" x1="0" y1={top + H} x2={W} y2={top + H} />
    </svg>
  );
}

/** The first windows on a line of blocks, and how one is read. An illustration: it carries no result. */
export function Windows({ blocks: W }: { blocks: number }) {
  const x = (b: number) => 40 + (b / (3 * W)) * 680;
  const n = (v: number) => v.toLocaleString("en-US");
  return (
    <svg viewBox="0 0 760 250" role="img" aria-label={`Timeline. Blocks 0 to ${n(W - 1)}: training only. From block ${n(W)} on, every ${n(W)} blocks a window closes and the models are graded. Below, a window is read by comparing the model's error with the error of a constant guess.`} focusable="false">
      <rect className="aiw-train" x={x(0)} y="38" width={x(W) - x(0)} height="34" rx="4" />
      <text className="aiw-t" x={x(0) + 10} y="59">
        Training only
      </text>
      {[1, 2].map((k) => (
        <g key={k}>
          <rect className="aiw-win" x={x(k * W) + 2} y="38" width={x(W) - x(0) - 4} height="34" rx="4" />
          <text className="aiw-t" x={x(k * W) + 12} y="59">
            Window {k}
          </text>
          <path className="aiw-flag" d={`M${x((k + 1) * W) - 2} 30 v-18 l12 5 l-12 5`} />
        </g>
      ))}
      <line className="aiw-axis" x1={x(0)} y1="84" x2={x(3 * W)} y2="84" />
      {[0, 1, 2, 3].map((k) => (
        <g key={k}>
          <line className="aiw-axis" x1={x(k * W)} y1="84" x2={x(k * W)} y2="92" />
          <text className="aiw-s" x={x(k * W)} y="108" textAnchor="middle">
            {k === 0 ? "Block 0" : n(k * W)}
          </text>
        </g>
      ))}
      <text className="aiw-s is-quiet" x={x(W) + 10} y="26">
        Scoring starts here
      </text>
      <text className="aiw-s" x={x(2 * W) + 28} y="14">
        A window closes
      </text>

      <text className="aiw-h" x="40" y="146">
        Reading one closed window (an illustration, not a result)
      </text>
      <text className="aiw-s" x="40" y="176">
        Constant guess
      </text>
      <rect className="aiw-bar-base" x="170" y="164" width="400" height="16" rx="4" />
      <text className="aiw-s" x="40" y="206">
        The model
      </text>
      <rect className="aiw-bar-model" x="170" y="194" width="270" height="16" rx="4" />
      <path className="aiw-gap" d="M440 202 H570" />
      <path className="aiw-gap" d="M570 196 v12 M440 196 v12" />
      <text className="aiw-s is-quiet" x="508" y="228" textAnchor="middle">
        the gap is the skill
      </text>
      <text className="aiw-s is-quiet" x="580" y="176">
        error
      </text>
    </svg>
  );
}

/** How far the chain is from the first scored window; null when it is not known. */
export function WindowProgress({ part }: { part: number | null }) {
  return (
    <svg viewBox="0 0 400 18" preserveAspectRatio="none" role="img" aria-label={part === null ? "Progress to the first scored window: unknown" : `Progress to the first scored window: ${Math.round(part * 100)} percent`} focusable="false">
      <rect className="aip-track" x="0" y="6" width="400" height="6" rx="3" />
      {part !== null ? <rect className="aip-fill" x="0" y="5" width={Math.max(4, part * 400)} height="8" rx="4" /> : null}
    </svg>
  );
}
