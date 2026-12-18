// The three small diagrams of "How a block is made". Plain SVG drawn from the tokens through CSS classes
// (home.css); the motion is CSS only and stops under reduced motion, where each diagram shows its end
// state. Each one has a text alternative; none carries a figure the text does not also state.

/** Step 1: many attempts, one of them far out in the tail of the distribution, beyond the difficulty. */
export function AttemptsDiagram() {
  return (
    <figure className="diagram">
      <svg viewBox="0 0 320 168" role="img" aria-label="A bell curve of simulated outcomes with a dashed difficulty line far to the right. Many attempts fall near the middle; one lands beyond the line and is marked." focusable="false">
        <path className="d-fill" d="M10 142C70 142 100 30 160 30S250 142 310 142Z" />
        <path className="d-curve" d="M10 142C70 142 100 30 160 30S250 142 310 142" fill="none" />
        <line className="d-axis" x1="10" y1="142" x2="310" y2="142" />
        <line className="d-threshold" x1="244" y1="52" x2="244" y2="148" />
        <text className="d-text" x="248" y="48">difficulty</text>
        {[
          [92, 118],
          [118, 84],
          [136, 66],
          [152, 54],
          [166, 52],
          [184, 66],
          [204, 92],
          [222, 114],
        ].map(([x, y], i) => (
          <circle key={x} className={`d-dot d-dot-${i + 1}`} cx={x} cy={y} r="3.6" />
        ))}
        <g className="d-win">
          <circle className="d-win-ring" cx="276" cy="132" r="9" />
          <circle className="d-win-core" cx="276" cy="132" r="4.6" />
        </g>
        <text className="d-text" x="276" y="160" textAnchor="middle">rarer</text>
      </svg>
      <figcaption className="sr-only">Many attempts fall near the middle of the distribution. One simulated event is rarer than the difficulty.</figcaption>
    </figure>
  );
}

/** Step 2: the winning attempt, replayed by every node, each node agreeing. */
export function ReplayDiagram() {
  const nodes: Array<[number, number]> = [
    [56, 38],
    [264, 38],
    [56, 130],
    [264, 130],
  ];
  return (
    <figure className="diagram">
      <svg viewBox="0 0 320 168" role="img" aria-label="One block in the centre, linked to four nodes. Each node runs the attempt again and shows a check mark when its result matches." focusable="false">
        {nodes.map(([x, y], i) => (
          <line key={i} className={`d-link d-link-${i + 1}`} x1="160" y1="84" x2={x} y2={y} />
        ))}
        <rect className="d-block" x="138" y="62" width="44" height="44" rx="6" />
        <path className="d-block-mark" d="M150 90v-12l10-6 10 6v12l-10 6z" fill="none" />
        {nodes.map(([x, y], i) => (
          <g key={i} className={`d-node d-node-${i + 1}`}>
            <circle className="d-node-ring" cx={x} cy={y} r="17" />
            <path className="d-check" d={`M${x - 6} ${y + 0.5}l4.5 4.5 8-9.5`} fill="none" />
          </g>
        ))}
        <text className="d-text" x="160" y="160" textAnchor="middle">every node runs it again</text>
      </svg>
      <figcaption className="sr-only">Four nodes each run the winning attempt again. They accept the block only if their results match.</figcaption>
    </figure>
  );
}

/** Step 3: the subsidy split, 90 % miners and 10 % Development Fund (the site's current text). */
export function RewardDiagram() {
  return (
    <figure className="diagram">
      <svg viewBox="0 0 320 168" role="img" aria-label="A bar split in two: 90 percent to miners, 10 percent to the Development Fund." focusable="false">
        <rect className="d-bar d-bar-miners" x="20" y="64" width="252" height="40" rx="5" />
        <rect className="d-bar d-bar-fund" x="278" y="64" width="22" height="40" rx="5" />
        <text className="d-bar-label" x="34" y="89">90 %</text>
        <text className="d-text" x="20" y="126">Miners</text>
        <text className="d-text" x="300" y="126" textAnchor="end">Development Fund 10 %</text>
      </svg>
      <figcaption className="sr-only">Every subsidy: 90 percent to miners, 10 percent to the Development Fund.</figcaption>
    </figure>
  );
}
