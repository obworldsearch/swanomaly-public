// The six drawings of "How it works", one per chapter. Plain SVG painted from the tokens through CSS classes (story.css):
// where the browser can link animation to scroll, each drawing plays out as its chapter is pinned; everywhere else (reduced motion,
// older browsers, phones) it simply shows its finished state. Every drawing has a text alternative and states nothing the chapter's
// text does not also say. The recorded block in chapter 3 is the one the home page shows (lib/recorded.ts).
import { RECORDED_TIP } from "@/lib/recorded";
import { groupOfTable } from "@/lib/scene";
import { LAUNCH_TABLES } from "@/lib/site";

const mid = (v: string, head = 8, tail = 8) => `${v.slice(0, head)}…${v.slice(-tail)}`;

/** Chapter 1: the launch tables on a ring; a hand spins and settles on the one that was drawn. */
export function DrawArt() {
  const cx = 240;
  const cy = 180;
  const r = 124;
  const chosen = 6;
  return (
    <figure className="sa sa-draw">
      <svg viewBox="0 0 480 360" role="img" aria-label="Seven simulation tables on a ring. A hand spins, then rests on one of them: the table drawn for this block." focusable="false">
        <circle className="sa-ring" cx={cx} cy={cy} r={r} />
        <circle className="sa-ring is-inner" cx={cx} cy={cy} r={r * 0.46} />
        {LAUNCH_TABLES.map((t, i) => {
          // The picked table sits at the bottom, where the hand rests (rotate(180deg) in story.css); the others are spread evenly round the ring.
          const a = (90 + (i - chosen) * (360 / LAUNCH_TABLES.length)) * (Math.PI / 180);
          const x = cx + Math.cos(a) * r;
          const y = cy + Math.sin(a) * r;
          const g = groupOfTable(t.id) ?? "none";
          const pick = i === chosen;
          return (
            <g key={t.code} className={`sa-node fam fam-${g}${pick ? " is-picked" : ""}`}>
              {pick ? <circle className="sa-pick-ring" cx={x} cy={y} r="20" /> : null}
              <circle className="sa-node-halo" cx={x} cy={y} r="13" />
              <circle className="sa-node-core" cx={x} cy={y} r={pick ? 7 : 5} />
            </g>
          );
        })}
        <g className="sa-hand">
          <line x1={cx} y1={cy} x2={cx} y2={cy - r + 22} />
          <circle cx={cx} cy={cy} r="5" />
        </g>
        <text className="sa-label is-strong sa-pick-label" x={cx} y={cy + r + 44} textAnchor="middle">
          {LAUNCH_TABLES[chosen]!.code} · drawn for this block
        </text>
      </svg>
      <figcaption className="sr-only">One of the seven launch tables is drawn for each block. Here the draw rests on {LAUNCH_TABLES[chosen]!.code}.</figcaption>
    </figure>
  );
}

/** Chapter 2: many attempts pile up in the middle of the curve; one lands beyond the difficulty. */
export function SearchArt() {
  const dots: Array<[number, number]> = [
    [150, 276],
    [178, 236],
    [196, 204],
    [214, 182],
    [236, 170],
    [258, 178],
    [280, 196],
    [302, 226],
    [326, 258],
    [346, 278],
  ];
  return (
    <figure className="sa sa-search">
      <svg viewBox="0 0 480 360" role="img" aria-label="A bell curve of simulated outcomes. Attempts gather near the middle. A dashed difficulty line sits far to the right, and one attempt lands beyond it." focusable="false">
        <path className="sa-fill" d="M40 300C130 300 170 120 240 120S350 300 440 300Z" />
        <path className="sa-curve" d="M40 300C130 300 170 120 240 120S350 300 440 300" fill="none" />
        <line className="sa-axis" x1="40" y1="300" x2="440" y2="300" />
        <line className="sa-threshold" x1="372" y1="150" x2="372" y2="308" />
        <text className="sa-label" x="378" y="146">difficulty</text>
        {dots.map(([x, y], i) => (
          <circle key={x} className={`sa-dot sa-i${i + 1}`} cx={x} cy={y - 8} r="5" />
        ))}
        <g className="sa-win">
          <circle className="sa-win-ring" cx="408" cy="286" r="13" />
          <circle className="sa-win-core" cx="408" cy="286" r="6.5" />
        </g>
        <text className="sa-label is-strong sa-win-label" x="408" y="330" textAnchor="middle">rarer than the difficulty</text>
      </svg>
      <figcaption className="sr-only">Many attempts fall near the middle of the distribution. One simulated event is rarer than the difficulty.</figcaption>
    </figure>
  );
}

/** Chapter 3: the block header in the clear: nonce, trace digest, rarity. The numbers are a recorded block's. */
export function RevealArt() {
  const t = RECORDED_TIP;
  const rows: Array<[string, string]> = [
    ["Block", `${t.height} · recorded`],
    ["Nonce", mid(t.nonce)],
    ["Trace digest", mid(t.traceDigest)],
    ["Rarity", `${t.rarityBits} bits`],
  ];
  return (
    <figure className="sa sa-reveal">
      <svg viewBox="0 0 480 360" role="img" aria-label="A block header shown in the clear, with its nonce, its trace digest and its rarity, as recorded on a development network." focusable="false">
        <rect className="sa-card" x="36" y="56" width="408" height="248" rx="10" />
        <line className="sa-axis" x1="36" y1="102" x2="444" y2="102" />
        <text className="sa-label is-strong" x="58" y="86">BLOCK HEADER</text>
        <g className="sa-eye" transform="translate(396 72)">
          <path d="M-14 0s6-9 14-9 14 9 14 9-6 9-14 9-14-9-14-9Z" fill="none" />
          <circle cx="0" cy="0" r="3.4" />
        </g>
        {rows.map(([k, v], i) => (
          <g key={k} className={`sa-row sa-r${i + 1}`}>
            <text className="sa-key" x="58" y={140 + i * 42}>{k}</text>
            <text className="sa-val" x="176" y={140 + i * 42}>{v}</text>
            <line className="sa-axis" x1="58" y1={152 + i * 42} x2="422" y2={152 + i * 42} />
          </g>
        ))}
        <text className="sa-label sa-public" x="240" y="334" textAnchor="middle">public: anyone can run the table on this nonce</text>
      </svg>
      <figcaption className="sr-only">A recorded block header lists its nonce, its trace digest and its rarity in the clear. Anyone can run the table on that nonce.</figcaption>
    </figure>
  );
}

/** Chapter 4: one block and four nodes; each node runs the attempt again and a check mark draws when its result matches. */
export function ReplayArt() {
  const nodes: Array<[number, number]> = [
    [86, 86],
    [394, 86],
    [86, 274],
    [394, 274],
  ];
  return (
    <figure className="sa sa-replay">
      <svg viewBox="0 0 480 360" role="img" aria-label="One block in the centre linked to four nodes. Each node runs the attempt again and a check mark appears when its result matches." focusable="false">
        {nodes.map(([x, y], i) => (
          <line key={i} className={`sa-link sa-l${i + 1}`} x1="240" y1="180" x2={x} y2={y} />
        ))}
        <rect className="sa-block" x="208" y="148" width="64" height="64" rx="9" />
        <path className="sa-block-mark" d="M224 192v-18l16-9 16 9v18l-16 9z" fill="none" />
        {nodes.map(([x, y], i) => (
          <g key={i} className={`sa-nodebox sa-n${i + 1}`}>
            <circle className="sa-node-ring" cx={x} cy={y} r="26" />
            <path className="sa-check" pathLength={1} d={`M${x - 9} ${y + 1}l7 7 12-14`} fill="none" />
          </g>
        ))}
        <text className="sa-label is-strong sa-accepted" x="240" y="334" textAnchor="middle">results match: the block is accepted</text>
      </svg>
      <figcaption className="sr-only">Four nodes each run the winning attempt again. They accept the block only if their results match.</figcaption>
    </figure>
  );
}

/** Chapter 5: the small model whose state is part of the chain, stepped by every node. */
export function AiArt() {
  return (
    <figure className="sa sa-ai">
      <svg viewBox="0 0 480 360" role="img" aria-label="A box labelled model state, part of the chain: a small model linked to a row of blocks." focusable="false">
        <rect className="sa-box" x="96" y="52" width="288" height="136" rx="12" />
        <text className="sa-label is-strong" x="240" y="88" textAnchor="middle">MODEL STATE</text>
        <text className="sa-label" x="240" y="112" textAnchor="middle">part of the chain</text>
        {[0, 1, 2, 3, 4, 5, 6, 7].map((k) => (
          <rect key={k} className="sa-cell" x={128 + k * 29} y="136" width="21" height="21" rx="4" />
        ))}
        <path className="sa-feed" d="M240 188V236" fill="none" />
        <text className="sa-label" x="256" y="216">the same step on every node</text>
        {[0, 1, 2, 3, 4].map((k) => (
          <rect key={k} className="sa-chain" x={70 + k * 70} y="254" width="44" height="44" rx="7" />
        ))}
        <line className="sa-axis" x1="30" y1="276" x2="450" y2="276" />
        <text className="sa-label" x="240" y="332" textAnchor="middle">no gradient is sent over the network</text>
      </svg>
      <figcaption className="sr-only">The model’s state follows from the chain: every node takes the same step, and no gradient is sent over the network. No result is promised.</figcaption>
    </figure>
  );
}

/** Chapter 6: public attempts, an analysis tool that would only propose (planned, none runs today), the founder confirms. */
export function StudyArt() {
  return (
    <figure className="sa sa-study">
      <svg viewBox="0 0 480 360" role="img" aria-label="Three steps left to right: the public attempts, the AI that proposes (planned), and the founder who confirms." focusable="false">
        <rect className="sa-box" x="22" y="118" width="124" height="124" rx="10" />
        <text className="sa-label is-strong" x="84" y="172" textAnchor="middle">PUBLIC</text>
        <text className="sa-label is-strong" x="84" y="192" textAnchor="middle">ATTEMPTS</text>
        <path className="sa-arrow sa-a1" d="M150 180H176m-8-8 8 8-8 8" fill="none" />
        <rect className="sa-planned" x="178" y="118" width="124" height="124" rx="10" />
        <text className="sa-label is-strong" x="240" y="164" textAnchor="middle">THE AI</text>
        <text className="sa-label is-strong" x="240" y="184" textAnchor="middle">PROPOSES</text>
        <text className="sa-label" x="240" y="206" textAnchor="middle">planned</text>
        <path className="sa-arrow sa-a2" d="M306 180H332m-8-8 8 8-8 8" fill="none" />
        <rect className="sa-box is-final" x="334" y="118" width="124" height="124" rx="10" />
        <text className="sa-label is-strong" x="396" y="172" textAnchor="middle">THE FOUNDER</text>
        <text className="sa-label is-strong" x="396" y="192" textAnchor="middle">CONFIRMS</text>
        <text className="sa-label sa-miners" x="240" y="300" textAnchor="middle">miners get their rewards and no right over any result</text>
      </svg>
      <figcaption className="sr-only">Attempts are public. No automated analysis runs today: an AI that only proposes is planned. Only the founder confirms a discovery. Miners get their rewards and no right over any result.</figcaption>
    </figure>
  );
}
