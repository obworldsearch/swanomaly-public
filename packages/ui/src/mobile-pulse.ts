// The "network pulse" card of the mobile wallet, as pure data: what the public API said about the chain, turned into the exact
// words and shapes the card shows. Nothing here invents a figure: a field the API did not give stays null, and the wording
// says what a figure counts. In particular the address count is a count of distinct address strings the chain has shown, never
// of people or of holders of funds (one person can use several addresses).

/** The part of `GET /v1/network` the card reads. */
export interface PulseNetwork {
  height: number;
  window_blocks: number;
  mean_block_time_ms: number;
  addresses_seen: number;
}

/** The part of `GET /v1/network/history` the card reads. */
export interface PulseHistory {
  /** Last block the figures include. */
  height: number;
  tip: number;
  /** False while the first scan of a long chain is unfinished: the figures are exact through `height` only. */
  complete: boolean;
  total: number;
  /** First sightings in the blocks of the 24 hours before the last scanned block. */
  last_day: { blocks: number; seconds: number; new: number };
  points: { height: number; timestamp: number; total: number }[];
}

export interface PulseInput {
  /** The tip the wallet last read (`GET /v1/status`), when known. */
  height: number | null;
  network: PulseNetwork | null;
  history: PulseHistory | null;
}

export interface PulseModel {
  /** The tip, from the newest source among the three; null when none answered. */
  height: number | null;
  heightText: string;
  /** "About 3.0 s between blocks, over the last 120 blocks"; null when the API gave no usable mean. */
  blockTime: { seconds: number; text: string } | null;
  addresses: {
    total: number;
    text: string;
    /** What the figure counts, always shown beside it. */
    note: string;
    /** True while the first scan is unfinished: the figure is exact through `throughHeight` only. */
    partial: boolean;
    throughHeight: number | null;
    /** "Counted through block 1,200 of 2,000." only when partial. */
    partialText: string | null;
  } | null;
  /** New addresses in the recent day of blocks, with the span it really covers. */
  newRecently: { count: number; text: string } | null;
  /** The cumulative totals of the series, oldest first; at least two values, else null. */
  series: number[] | null;
  /** "waiting" while nothing has answered yet, "partial" while the first scan is unfinished, "live" otherwise, "unavailable" when the figures could not be read. */
  state: "waiting" | "live" | "partial" | "unavailable";
}

const group = (n: number) => Math.round(n).toLocaleString("en-US");

/** "about 3 h", "about 25 min", "about 40 s": a span of blocks in words, rounded, never longer than it is. */
export function spanText(seconds: number): string {
  if (!Number.isFinite(seconds) || seconds < 0) return "";
  if (seconds >= 86_400 * 0.95) return "24 hours";
  if (seconds >= 3_600) return `${Math.max(1, Math.floor(seconds / 3_600))} h`;
  if (seconds >= 60) return `${Math.max(1, Math.floor(seconds / 60))} min`;
  return `${Math.max(1, Math.floor(seconds))} s`;
}

export const ADDRESS_NOTE = "Distinct addresses the chain has shown. One person can use several, so this is not a count of people.";

export function pulseModel(input: PulseInput, networkError = false): PulseModel {
  const { network, history } = input;
  const height = [input.height, network?.height ?? null, history?.tip ?? null].reduce<number | null>((best, h) => (h !== null && (best === null || h > best) ? h : best), null);

  let blockTime: PulseModel["blockTime"] = null;
  if (network && network.mean_block_time_ms > 0 && network.window_blocks >= 2) {
    const seconds = network.mean_block_time_ms / 1000;
    blockTime = { seconds, text: `About ${seconds.toFixed(seconds < 10 ? 1 : 0)} s between blocks, over the last ${group(network.window_blocks)} blocks` };
  }

  let addresses: PulseModel["addresses"] = null;
  if (history) {
    const partial = !history.complete;
    addresses = {
      total: history.total,
      text: group(history.total),
      note: ADDRESS_NOTE,
      partial,
      throughHeight: history.height,
      partialText: partial ? `Counted through block ${group(history.height)} of ${group(history.tip)}.` : null,
    };
  } else if (network) {
    addresses = { total: network.addresses_seen, text: group(network.addresses_seen), note: ADDRESS_NOTE, partial: false, throughHeight: null, partialText: null };
  }

  let newRecently: PulseModel["newRecently"] = null;
  if (history && history.last_day.seconds > 0) {
    const n = history.last_day.new;
    const span = spanText(history.last_day.seconds);
    newRecently = { count: n, text: `${group(n)} new in the last ${span} of blocks` };
  }

  const series = history && history.points.length >= 2 ? history.points.map((p) => p.total) : null;
  const state: PulseModel["state"] = history ? (history.complete ? "live" : "partial") : network ? "live" : networkError ? "unavailable" : "waiting";
  return { height, heightText: height === null ? "Not read yet" : group(height), blockTime, addresses, newRecently, series, state };
}

/** An SVG path for a small line chart: values scaled to the box, a flat series drawn through the middle. `null` under two values. */
export function sparkPath(values: readonly number[] | null, width: number, height: number, pad = 2): { line: string; area: string } | null {
  if (!values || values.length < 2) return null;
  const lo = Math.min(...values);
  const hi = Math.max(...values);
  const span = hi - lo;
  const w = width - pad * 2;
  const h = height - pad * 2;
  const pts = values.map((v, i) => {
    const x = pad + (i / (values.length - 1)) * w;
    const y = span === 0 ? pad + h / 2 : pad + h - ((v - lo) / span) * h;
    return [Math.round(x * 100) / 100, Math.round(y * 100) / 100] as const;
  });
  const line = pts.map(([x, y], i) => `${i === 0 ? "M" : "L"}${x} ${y}`).join(" ");
  const last = pts[pts.length - 1]!;
  const first = pts[0]!;
  return { line, area: `${line} L${last[0]} ${height - pad} L${first[0]} ${height - pad} Z` };
}
