// The hashrate heartbeat (premium direction, signature moment 6): the maths behind the calm, pulsing trace of attempts per
// second. Pure functions, so the drawing component only paints what these return and the behaviour is unit-tested.
import { hashrate } from "@swanomaly/ui";

export interface Sample {
  /** Milliseconds, from a monotonic clock. */
  t: number;
  /** Attempts per second at that moment. */
  rate: number;
  /** Shares found since the miner started, to place the share ticks. */
  shares: number;
}

/** The trace shows the last 90 seconds. */
export const WINDOW_MS = 90_000;
/** Samples older than the window plus this margin are dropped, so the line leaves the plot instead of ending in it. */
const KEEP_MS = WINDOW_MS + 6_000;

/** Appends a sample and drops the ones that left the window. Returns a new array; ignores a sample that is not newer. */
export function pushSample(buf: readonly Sample[], s: Sample): Sample[] {
  if (!Number.isFinite(s.rate) || s.rate < 0) return [...buf];
  const last = buf.at(-1);
  if (last && s.t <= last.t) return [...buf];
  const out = [...buf, s];
  const from = s.t - KEEP_MS;
  let drop = 0;
  while (drop < out.length - 1 && out[drop]!.t < from) drop += 1;
  return drop ? out.slice(drop) : out;
}

/** Exponential moving average: keeps the line calm without hiding a real change. */
export function smooth(values: readonly number[], alpha = 0.35): number[] {
  const out: number[] = [];
  let acc: number | null = null;
  for (const v of values) {
    acc = acc === null ? v : acc + alpha * (v - acc);
    out.push(acc);
  }
  return out;
}

/** The top of the plot: a round number just above the largest value (1, 2, 2.5, 5 or 10 times a power of ten), never zero. */
export function niceMax(v: number): number {
  if (!Number.isFinite(v) || v <= 0) return 1;
  const target = v * 1.12;
  const mag = 10 ** Math.floor(Math.log10(target));
  for (const step of [1, 1.5, 2, 2.5, 3, 4, 5, 6, 8, 10]) if (step * mag >= target) return step * mag;
  return 10 * mag;
}

export interface Plot {
  /** Points in CSS pixels, oldest first. */
  points: Array<[number, number]>;
  /** Value at the top of the plot. */
  max: number;
  /** The newest point. */
  head: [number, number] | null;
}

/**
 * Maps the samples to pixels for a plot of `w` by `h` with `pad` pixels above and below. `now` is the time at the right edge:
 * passing a moving `now` makes the trace glide left between two samples.
 */
export function trace(samples: readonly Sample[], now: number, w: number, h: number, pad = 10, ceiling?: number): Plot {
  const shown = samples.filter((s) => s.t >= now - WINDOW_MS - 2_000);
  if (shown.length === 0) return { points: [], max: ceiling ?? 1, head: null };
  const values = smooth(shown.map((s) => s.rate));
  const max = ceiling ?? niceMax(Math.max(...values));
  const points = shown.map((s, i): [number, number] => [((s.t - (now - WINDOW_MS)) / WINDOW_MS) * w, pad + (1 - Math.min(1, values[i]! / max)) * (h - 2 * pad)]);
  return { points, max, head: points.at(-1) ?? null };
}

/** Times at which the share count went up: the share ticks above the trace. */
export function shareTicks(samples: readonly Sample[]): number[] {
  const out: number[] = [];
  for (let i = 1; i < samples.length; i++) if (samples[i]!.shares > samples[i - 1]!.shares) out.push(samples[i]!.t);
  return out;
}

export type Trend = "collecting" | "steady" | "rising" | "falling";

/** Compares the first and the last third of the window. A change under 10 % is "steady". */
export function trendOf(samples: readonly Sample[]): Trend {
  if (samples.length < 6) return "collecting";
  const third = Math.floor(samples.length / 3);
  const mean = (xs: readonly Sample[]) => xs.reduce((a, s) => a + s.rate, 0) / xs.length;
  const a = mean(samples.slice(0, third));
  const b = mean(samples.slice(-third));
  if (a <= 0) return b > 0 ? "rising" : "steady";
  const r = b / a;
  return r > 1.1 ? "rising" : r < 0.9 ? "falling" : "steady";
}

/** The text alternative of the canvas: what a person would read off the trace. */
export function describeTrace(samples: readonly Sample[], running: boolean): string {
  if (!running) return "Hashrate trace: the miner is not running.";
  const last = samples.at(-1);
  if (!last) return "Hashrate trace: collecting the first samples.";
  const t = trendOf(samples);
  const now = hashrate(last.rate);
  if (t === "collecting") return `Hashrate trace: ${now}, collecting more samples.`;
  return `Hashrate trace over the last ${Math.round(Math.min(WINDOW_MS, last.t - samples[0]!.t) / 1000)} seconds: ${t === "steady" ? "steady at" : t === "rising" ? "rising to" : "falling to"} ${now}.`;
}

/**
 * The figure shown beside the trace: the rate while mining, `null` (shown as unknown, never 0) while it is not. While a table is
 * mined (`mining`), 0 means that no batch of it has finished yet: unknown too.
 */
export function currentRate(running: boolean, rate: number | undefined, mining = false): number | null {
  if (!running || rate === undefined || !Number.isFinite(rate)) return null;
  return mining && rate === 0 ? null : rate;
}

/** Splits "48.2 kH/s" into its figure and unit, so the unit can be set in a lighter weight. */
export function rateParts(rate: number | null): { figure: string; unit: string } | null {
  if (rate === null) return null;
  const [figure = "", unit = ""] = hashrate(rate).split(" ");
  return { figure, unit };
}
