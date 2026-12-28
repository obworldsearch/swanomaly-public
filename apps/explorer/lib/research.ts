// The research beside the chain, read on the server from the research service (public, read only, no key) and kept in memory for a
// while. The texts of the studies are shown as they were written: this file selects and trims, it rewrites nothing.
import type { SceneStar } from "@swanomaly/ui/stage";

import { pooled, remember, rememberBy } from "@swanomaly/ui/remember";
import { discoveryUrl } from "./site.ts";

async function read<T>(path: string): Promise<T> {
  const r = await fetch(`${process.env.SWANOMALY_DISCOVERY_API ?? discoveryUrl()}/api/${path}`, { cache: "no-store", signal: AbortSignal.timeout(20_000), headers: { accept: "application/json" } });
  if (!r.ok) throw new Error(`research ${path}: ${r.status}`);
  return (await r.json()) as T;
}
const MIN = 60_000;

/* ---- the star search ---- */
export interface PilotStats {
  stars: number;
  signals: number;
  categories: Record<string, number>;
  names: Record<string, string>;
}
export const pilotStats = remember<PilotStats>(5 * MIN, async () => {
  const p = await read<{ stars_analysed: number; signals_recorded: number; categories: Record<string, number>; category_names: Record<string, string> }>("pilot/stats");
  return { stars: p.stars_analysed, signals: p.signals_recorded, categories: p.categories, names: p.category_names };
});

/** The outcomes, in the order they are listed. */
export const OUTCOMES = ["known_object", "known_false_positive", "passed_not_candidate", "other_rejected", "artefact_rejected", "not_physical", "below_threshold", "candidate"] as const;

export const sky = remember<SceneStar[]>(30 * MIN, async () => {
  const s = await read<{ stars: [tic: number, ra: number, dec: number, tmag: number, state: string][] }>("pilot/sky");
  const two = (n: number) => Math.round(n * 100) / 100;
  return s.stars.map((x) => [two(x[1]), two(x[2]), x[4] === "known" ? 1 : 0, x[0]] as const);
});

interface RawSignal {
  id: string;
  tic: number;
  sector: number;
  n: number;
  period: number;
  duration: number;
  depth: number;
  snr: number;
  transits: number;
  category: string;
  sentence: string;
}
/** A signal: star, sector, number, period in days, duration in hours, depth as a part of 1, signal to noise, transits, outcome. */
export type SignalRow = readonly [tic: number, sector: number, n: number, period: number, hours: number, depth: number, snr: number, transits: number, outcome: string];
export const signalId = (s: SignalRow): string => `${s[0]}-s${s[1]}-${s[2]}`;

export const signals = remember<SignalRow[]>(30 * MIN, async () => {
  const first = await read<{ total: number; items: RawSignal[] }>("pilot/signals?limit=200&offset=0");
  const offsets = Array.from({ length: Math.max(0, Math.ceil(first.total / 200) - 1) }, (_, i) => (i + 1) * 200);
  // Two at a time: the research service answers one after the other, and six at once made each of them wait past its limit after a start.
  const rest = await pooled(offsets, 2, (o) => read<{ items: RawSignal[] }>(`pilot/signals?limit=200&offset=${o}`));
  if (rest.some((r) => r === null)) throw new Error("the list of signals is incomplete");
  const sig = (n: number, d: number) => Number(n.toPrecision(d));
  return [first, ...rest].flatMap((p) => p!.items).map((s): SignalRow => [s.tic, s.sector, s.n, sig(s.period, 7), sig(s.duration * 24, 3), sig(s.depth, 4), sig(s.snr, 4), s.transits, s.category]);
});

const RANK: Record<string, number> = { not_physical: 2, known_object: 1 };
/** The signals in the order they are listed: the strongest first, then the objects already known, then what is not a real measurement. */
export async function signalRows(): Promise<SignalRow[] | null> {
  const all = await signals();
  return all && [...all].sort((a, b) => (RANK[a[8]] ?? 0) - (RANK[b[8]] ?? 0) || b[6] - a[6]);
}

export interface SignalDetail {
  sentence: string;
  star: { teff: number | null; radius: number | null; tmag: number | null; logg: number | null };
  file: string;
  reproduce: string;
  tally: { pass: number; fail: number; unknown: number };
  criteria: { name: string; rule: string; result: string; value: number | string | null; unit: string | null }[];
  timeline: { step: string; state: string; text: string }[];
  /** Folded on the period: hours from the middle of the dip, relative brightness. */
  folded: [number[], number[]];
  /** The whole observation: days, relative brightness. */
  curve: [number[], number[]];
}
interface RawDetail {
  signal: RawSignal;
  star: Record<string, number | null>;
  observation: { file: string };
  tally: SignalDetail["tally"];
  criteria: SignalDetail["criteria"];
  timeline: SignalDetail["timeline"];
  reproduce: string;
  plots: { curve: { time: (number | null)[]; flux: (number | null)[] }; folded: { hours: (number | null)[]; flux: (number | null)[] } };
}
function thin(x: readonly (number | null)[], y: readonly (number | null)[], most: number): [number[], number[]] {
  const pts = x.flatMap((a, i) => (a === null || y[i] === null || y[i] === undefined ? [] : [[a, y[i]!] as const]));
  const step = Math.max(1, Math.ceil(pts.length / most));
  const kept = pts.filter((_, i) => i % step === 0);
  return [kept.map((p) => Number(p[0].toPrecision(6))), kept.map((p) => Number(p[1].toPrecision(6)))];
}
export const signalDetail = rememberBy<SignalDetail>(30 * MIN, 300, async (id) => {
  const d = await read<RawDetail>(`pilot/signals/${encodeURIComponent(id)}`);
  const n = (k: string) => d.star?.[k] ?? null;
  return {
    sentence: d.signal.sentence,
    star: { teff: n("teff"), radius: n("radius"), tmag: n("tmag"), logg: n("logg") },
    file: d.observation.file,
    reproduce: d.reproduce,
    tally: d.tally,
    criteria: d.criteria.map(({ name, rule, result, value, unit }) => ({ name, rule, result, value, unit })),
    timeline: d.timeline.map(({ step, state, text }) => ({ step, state, text })),
    folded: thin(d.plots.folded.hours, d.plots.folded.flux, 700),
    curve: thin(d.plots.curve.time, d.plots.curve.flux, 800),
  };
});

export interface PilotTest {
  hidden: number;
  recovered: number;
  passed: number;
  real: number;
  inverted: number;
}
export const pilotTest = remember<PilotTest>(30 * MIN, async () => {
  const r = await read<{ injections: { overall: { recovered: number; of: number }; recovered_and_passing_vetting: { recovered: number } }; inverted_control: { real: { survivors: number }; inverted: { survivors: number } } }>("pilot/report");
  return { hidden: r.injections.overall.of, recovered: r.injections.overall.recovered, passed: r.injections.recovered_and_passing_vetting.recovered, real: r.inverted_control.real.survivors, inverted: r.inverted_control.inverted.survivors };
});

/* ---- the seven subjects ---- */
export interface Finding {
  id: string;
  level: string;
  title: string;
  text: string;
  value: string | null;
  limits: string;
  domain: string;
}
export interface Failure {
  title: string;
  text: string;
  domain: string;
}
const flat = (v: unknown): string => (Array.isArray(v) ? v.map(String).join(" ") : v === null || v === undefined ? "" : String(v));
const scalar = (v: unknown): string | null => (typeof v === "number" ? String(Number(v.toPrecision(4))) : typeof v === "string" && v !== "" ? v : null);

export const results = remember<{ found: Finding[]; failed: Failure[]; levels: Record<string, string> }>(10 * MIN, async () => {
  const r = await read<{ results: Record<string, unknown>[]; negative_results: { domain: string; item: unknown }[]; levels: Record<string, string> }>("results");
  return {
    levels: r.levels,
    found: r.results.map((q) => ({ id: `${q.domain}-${q.id}`, level: flat(q.level), title: flat(q.title), text: flat(q.summary), value: scalar(q.value), limits: flat(q.limits), domain: flat(q.domain) })),
    failed: r.negative_results.map((q) => {
      const i = q.item as { title?: string; id?: string; summary?: string } | string;
      return typeof i === "string" ? { title: i, text: "", domain: q.domain } : { title: flat(i.title ?? i.id), text: flat(i.summary), domain: q.domain };
    }),
  };
});

export interface StudyChart {
  title: string;
  kind: "line" | "bar" | "hist" | "scatter" | "map";
  x: string;
  y: string;
  series: { name: string; x: (number | string)[]; y: (number | null)[] }[];
}
export interface Study {
  title: string;
  updated: string;
  tests: { passed: number; failed: number };
  limits: string[];
  done: string[];
  data: { name: string; licence: string }[];
  charts: StudyChart[];
  withheld: string | null;
  reproduce: string;
  verdict: { text: string; again: string; science: string; module: string };
}
interface RawStudy {
  title: string;
  updated: string;
  tests: { passed: number; failed: number };
  blockers: string[];
  features_done: unknown[];
  data: { name: string; licence: string }[];
  charts: { title: string; kind: StudyChart["kind"]; x_label: string; y_label: string; series: { name: string; x: (number | string)[]; y: (number | null)[] }[] }[];
  charts_withheld?: string | null;
  reproduce: string;
  verdict: { text: string; reproduction: string; science: { text: string }; module: { text: string }; open_points: string[] };
}
export const study = rememberBy<Study>(30 * MIN, 20, async (code) => {
  const d = await read<RawStudy>(`domains/${encodeURIComponent(code)}`);
  const cut = <A,>(a: A[], n: number) => {
    const step = Math.max(1, Math.ceil(a.length / n));
    return a.filter((_, i) => i % step === 0);
  };
  return {
    title: d.title,
    updated: d.updated.slice(0, 10),
    tests: d.tests,
    limits: [...d.blockers, ...d.verdict.open_points],
    done: d.features_done.map((f) => (typeof f === "string" ? f : JSON.stringify(f))),
    data: Array.isArray(d.data) ? d.data.map((q) => ({ name: q.name, licence: q.licence })) : [],
    charts: d.charts.map((c) => ({ title: c.title, kind: c.kind, x: c.x_label, y: c.y_label, series: c.series.map((s) => ({ name: s.name, x: cut(s.x, 480), y: cut(s.y, 480) })) })),
    withheld: d.charts_withheld ?? null,
    reproduce: d.reproduce,
    verdict: { text: d.verdict.text, again: d.verdict.reproduction, science: d.verdict.science.text, module: d.verdict.module.text },
  };
});

/* ---- forecasts, volunteers, sources ---- */
export interface Forecast {
  id: string;
  title: string;
  domain: string;
  issued: string;
  ends: string;
  sha256: string;
  state: string;
  anchored: boolean;
  probability: number | null;
}
export const forecasts = remember<Forecast[]>(10 * MIN, async () => {
  const f = await read<{ records: { id: string; title: string; domain: string; issued_at: string; window_end: string; sha256: string; state: string; anchored: boolean; prediction: { probability?: string } }[] }>("findings/forecasts.json");
  return f.records.map((r) => ({ id: r.id, title: r.title, domain: r.domain, issued: r.issued_at, ends: r.window_end, sha256: r.sha256, state: r.state, anchored: r.anchored, probability: r.prediction.probability === undefined ? null : Number(r.prediction.probability) }));
});

export interface Volunteers {
  tasks: { issued: number; returned: number; validated: number; rejected: number };
  seen: number;
  active: number;
  kinds: { title: string; returned: number; validated: number; rejected: number }[];
}
export const volunteers = remember<Volunteers>(MIN, async () => {
  const s = await read<{ data: { tasks: Volunteers["tasks"]; workers: { seen_total: number; active_last_10_min: number }; kinds: Volunteers["kinds"] } | null }>("science/stats");
  if (!s.data) throw new Error("no figure yet");
  return { tasks: s.data.tasks, seen: s.data.workers.seen_total, active: s.data.workers.active_last_10_min, kinds: s.data.kinds };
});

export interface Source {
  name: string;
  url: string | null;
  licence: string;
  period: string;
  domain: string;
}
export const sources = remember<Source[]>(30 * MIN, async () => {
  const p = await read<{ sources: { name: string; url?: string; licence: string; period?: string; domain: string }[] }>("provenance");
  return p.sources.map((s) => ({ name: s.name, url: s.url && /^https:\/\//.test(s.url) ? s.url : null, licence: s.licence, period: s.period ?? "", domain: s.domain }));
});
