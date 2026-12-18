// Count-up easing shared by the animated figures.
const easeOutCubic = (p: number) => 1 - (1 - p) ** 3;

/** The value of a count-up at progress `p` in [0, 1]. */
export function tick(from: number, to: number, p: number): number {
  return Math.round(from + (to - from) * easeOutCubic(Math.min(1, Math.max(0, p))));
}
