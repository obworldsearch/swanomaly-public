// Pure helpers of the wallet screens (web, desktop and mobile may share them): how a balance reads, what changed since the
// last read, the balance trail drawn from the real history, the QR geometry, the hold-to-send timing and the recent
// recipients. Nothing here signs, derives or changes a rule, and nothing invents a number: every figure is computed from
// values the network returned.

/* ---------- Balance ---------- */

/** Whole and fractional part of a balance in cygnets (100,000,000 cygnets make 1 SWNM): at least `min` decimals, at most `max`, no trailing zeros beyond that. */
export function splitBalance(cygnets: number, min = 2, max = 8): { whole: string; fraction: string } {
  const whole = Math.floor(cygnets / 100_000_000);
  const rest = (cygnets - whole * 100_000_000).toString().padStart(8, "0").slice(0, max);
  const trimmed = rest.replace(/0+$/, "");
  return { whole: whole.toString().replace(/\B(?=(\d{3})+(?!\d))/g, ","), fraction: trimmed.length < min ? trimmed.padEnd(min, "0") : trimmed };
}

/** What arrived between two reads: the increase in cygnets, or `null` when nothing arrived or either read is unknown. */
export function receivedSince(previous: number | null, next: number | null): number | null {
  if (previous === null || next === null) return null;
  return next > previous ? next - previous : null;
}

/** The part of a transaction that matters to an address' balance. */
export interface NetTx {
  sender: string;
  recipient: string | null;
  amount: number | null;
  fee: number;
  kind: string;
}

/**
 * What a transaction did to the balance of `address`: minus amount and fee when it sent, plus the amount when it received.
 * `null` when it cannot be known (a kind other than a transfer, or no amount): the trail then stays unknown.
 */
export function netOf(tx: NetTx, address: string): number | null {
  if (tx.kind !== "transfer" || tx.amount === null) return null;
  const out = tx.sender === address;
  const into = tx.recipient === address;
  if (out && into) return -tx.fee;
  if (out) return -(tx.amount + tx.fee);
  if (into) return tx.amount;
  return null;
}

/**
 * The balance after each of the last `max` transactions, oldest first, ending at the current balance. `newestFirst` lists the
 * address' transactions as the network returns them. Returns `null` (nothing is drawn) when the balance is unknown, when a
 * transaction cannot be placed, or when walking back would go below zero: a trail that does not add up is never shown.
 */
export function balanceTrail(current: number | null, newestFirst: readonly NetTx[], address: string, max = 24): number[] | null {
  if (current === null || newestFirst.length === 0) return null;
  const used = newestFirst.slice(0, max);
  const points = [current];
  let running = current;
  for (const tx of used) {
    const net = netOf(tx, address);
    if (net === null) return null;
    running -= net;
    if (running < 0) return null;
    points.push(running);
  }
  return points.reverse();
}

/* ---------- Recent recipients ---------- */

export interface RecentRow {
  direction: "sent" | "received" | "moved" | "other";
  counterparty: string | null;
}

/** The last distinct addresses the wallet paid, newest first: a shortcut for the recipient step (the review step still shows the full address). */
export function recentRecipients(rows: readonly RecentRow[], max = 3): string[] {
  const seen = new Set<string>();
  for (const r of rows) {
    if (r.direction !== "sent" || r.counterparty === null || seen.has(r.counterparty)) continue;
    seen.add(r.counterparty);
    if (seen.size >= max) break;
  }
  return [...seen];
}

/* ---------- QR geometry ---------- */

export interface QrGeometry {
  /** Side of the square in modules, quiet zone included. */
  size: number;
  /** Top-left corner of each finder pattern (7 x 7 modules), quiet zone included. */
  finders: [number, number][];
  /** Dark modules outside the finders, as centres in module units. */
  dots: [number, number][];
}

/** The finder zones of a matrix of `n` modules, as top-left corners. */
const finderCorners = (n: number): [number, number][] => [
  [0, 0],
  [n - 7, 0],
  [0, n - 7],
];

/** A QR matrix as three finder squares and a list of dots, so a screen can draw them in its own style. */
export function qrGeometry(matrix: readonly (readonly boolean[])[], quiet = 2): QrGeometry {
  const n = matrix.length;
  const corners = finderCorners(n);
  const inFinder = (x: number, y: number) => corners.some(([fx, fy]) => x >= fx && x < fx + 7 && y >= fy && y < fy + 7);
  const dots: [number, number][] = [];
  matrix.forEach((row, y) =>
    row.forEach((on, x) => {
      if (on && !inFinder(x, y)) dots.push([x + quiet + 0.5, y + quiet + 0.5]);
    }),
  );
  return { size: n + quiet * 2, finders: corners.map(([x, y]) => [x + quiet, y + quiet] as [number, number]), dots };
}

/** The dots as one SVG path of small circles (radius `r` in module units), compact and drawn in a single fill. */
export function dotsPath(dots: readonly [number, number][], r = 0.46): string {
  return dots.map(([x, y]) => `M${x - r} ${y}a${r} ${r} 0 1 0 ${2 * r} 0a${r} ${r} 0 1 0 ${-2 * r} 0z`).join("");
}

/* ---------- Hold to send ---------- */

/** How long the send button is held before the payment is sealed. */
export const HOLD_MS = 1200;

/** Fraction of the hold done after `elapsed` ms, between 0 and 1. */
export function holdProgress(elapsed: number, hold = HOLD_MS): number {
  if (!(elapsed > 0)) return 0;
  return Math.min(1, elapsed / hold);
}

/* ---------- Sparkline path ---------- */

export interface TrailPath {
  line: string;
  area: string;
  last: [number, number];
}

/** A trail as a line and a filled area in a `w` x `h` box; a flat trail is drawn flat in the middle. */
export function trailPath(values: readonly number[], w = 240, h = 64, pad = 4): TrailPath | null {
  if (values.length < 2) return null;
  const min = Math.min(...values);
  const max = Math.max(...values);
  const span = max - min;
  const x = (i: number) => pad + (i * (w - 2 * pad)) / (values.length - 1);
  const y = (v: number) => (span === 0 ? h / 2 : h - pad - ((v - min) / span) * (h - 2 * pad));
  const pts = values.map((v, i) => [Number(x(i).toFixed(2)), Number(y(v).toFixed(2))] as [number, number]);
  const line = pts.map(([px, py], i) => `${i === 0 ? "M" : "L"}${px} ${py}`).join("");
  const last = pts[pts.length - 1]!;
  return { line, area: `${line}L${last[0]} ${h}L${pts[0]![0]} ${h}Z`, last };
}
