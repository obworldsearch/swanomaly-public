// The Science page's content (ADR 0107): ONE showcase candidate that the founder chooses, hidden
// until the founder signs off that exact text. The file lives outside the repository.
//
// The schema is a closed list. A field it does not know (raw data, a parameter, a second
// result) makes the whole file refused: nothing that helps copy the project has a place to go.
import { createHash } from "node:crypto";
import { readFileSync, statSync } from "node:fs";

export const CRITERIA = [
  ["plausible", "Physically plausible under a validated model"],
  ["novel", "Not found in the catalogues and literature checked"],
  ["reproduced", "Reproduced by an independent re-run"],
  ["expert", "Confirmed by a domain expert"],
] as const;
export type CriterionKey = (typeof CRITERIA)[number][0];

export interface Series {
  name: string;
  points: { x: number; y: number }[];
}
export interface ShowcaseChart {
  title: string;
  x_label: string;
  y_label: string;
  series: Series;
  reference: Series | null;
}
export interface Showcase {
  title: string;
  summary: string;
  criteria: Record<CriterionKey, { passed: boolean; basis: string }>;
  charts: ShowcaseChart[];
  supports: string[];
  against: string[];
  expert_view: { text: string; by: string | null } | null;
}
export interface SignOff {
  by: string;
  date: string;
  sha256: string;
}
export interface ScienceFile {
  /** `null`: the page is signed off and shows no candidate. */
  showcase: Showcase | null;
  sign_off: SignOff | null;
}

const LIMITS = { charts: 4, points: 60, items: 12, short: 160, long: 1_200, bytes: 200_000 };

class Refused extends Error {}
const refuse = (where: string): never => {
  // The place only, never the value: the text is private until it is signed off.
  throw new Refused(`science file refused at ${where}`);
};

function record(v: unknown, where: string, keys: readonly string[]): Record<string, unknown> {
  if (typeof v !== "object" || v === null || Array.isArray(v)) return refuse(where);
  const o = v as Record<string, unknown>;
  const found = Object.keys(o);
  if (found.length !== keys.length || !found.every((k) => keys.includes(k))) return refuse(`${where} (its fields)`);
  return o;
}
function text(v: unknown, where: string, max: number): string {
  return typeof v === "string" && v.trim() !== "" && v.length <= max ? v : refuse(where);
}
function list<T>(v: unknown, where: string, min: number, max: number, item: (x: unknown, where: string) => T): T[] {
  if (!Array.isArray(v) || v.length < min || v.length > max) return refuse(`${where} (${min} to ${max} entries)`);
  return v.map((x, i) => item(x, `${where}[${i}]`));
}

function series(v: unknown, where: string): Series {
  const o = record(v, where, ["name", "points"]);
  const points = list(o.points, `${where}.points`, 2, LIMITS.points, (p, at) => {
    const q = record(p, at, ["x", "y"]);
    return Number.isFinite(q.x) && Number.isFinite(q.y) ? { x: q.x as number, y: q.y as number } : refuse(at);
  });
  if (points.some((p, i) => i > 0 && p.x <= points[i - 1]!.x)) return refuse(`${where}.points (x must increase)`);
  return { name: text(o.name, `${where}.name`, LIMITS.short), points };
}

export function parseShowcase(v: unknown): Showcase {
  const o = record(v, "showcase", ["title", "summary", "criteria", "charts", "supports", "against", "expert_view"]);
  const criteria = record(o.criteria, "criteria", CRITERIA.map(([k]) => k));
  const item = (x: unknown, at: string) => text(x, at, LIMITS.long);
  return {
    title: text(o.title, "title", LIMITS.short),
    summary: text(o.summary, "summary", LIMITS.long),
    criteria: Object.fromEntries(
      CRITERIA.map(([k]) => {
        const c = record(criteria[k], `criteria.${k}`, ["passed", "basis"]);
        const passed = typeof c.passed === "boolean" ? c.passed : refuse(`criteria.${k}.passed`);
        return [k, { passed, basis: text(c.basis, `criteria.${k}.basis`, LIMITS.long) }];
      }),
    ) as Showcase["criteria"],
    charts: list(o.charts, "charts", 1, LIMITS.charts, (x, at) => {
      const c = record(x, at, ["title", "x_label", "y_label", "series", "reference"]);
      return {
        title: text(c.title, `${at}.title`, LIMITS.short),
        x_label: text(c.x_label, `${at}.x_label`, LIMITS.short),
        y_label: text(c.y_label, `${at}.y_label`, LIMITS.short),
        series: series(c.series, `${at}.series`),
        reference: c.reference === null ? null : series(c.reference, `${at}.reference`),
      };
    }),
    supports: list(o.supports, "supports", 1, LIMITS.items, item),
    // A showcase without a case against is not shown.
    against: list(o.against, "against", 1, LIMITS.items, item),
    expert_view:
      o.expert_view === null
        ? null
        : (() => {
            const e = record(o.expert_view, "expert_view", ["text", "by"]);
            return {
              text: text(e.text, "expert_view.text", LIMITS.long),
              by: e.by === null ? null : text(e.by, "expert_view.by", LIMITS.short),
            };
          })(),
  };
}

/** JSON with every object's keys sorted, so a hash depends on the content only. */
export function canonical(v: unknown): string {
  if (Array.isArray(v)) return `[${v.map(canonical).join(",")}]`;
  if (typeof v === "object" && v !== null) {
    const o = v as Record<string, unknown>;
    return `{${Object.keys(o)
      .sort()
      .map((k) => `${JSON.stringify(k)}:${canonical(o[k])}`)
      .join(",")}}`;
  }
  return JSON.stringify(v);
}

export const fingerprint = (showcase: unknown) => createHash("sha256").update(canonical(showcase)).digest("hex");

/**
 * What the page may show: the signed-off file, or `null` (the page does not exist). A change of one
 * character after the sign-off hides the page again.
 */
export function visible(raw: unknown): { showcase: Showcase | null; signOff: SignOff } | null {
  try {
    const file = record(raw, "file", ["showcase", "sign_off"]);
    if (file.sign_off === null) return null;
    const s = record(file.sign_off, "sign_off", ["by", "date", "sha256"]);
    const signOff = {
      by: text(s.by, "sign_off.by", LIMITS.short),
      date: /^\d{4}-\d{2}-\d{2}$/.test(String(s.date)) ? String(s.date) : refuse("sign_off.date"),
      sha256: String(s.sha256),
    };
    if (signOff.sha256 !== fingerprint(file.showcase)) return null;
    return { showcase: file.showcase === null ? null : parseShowcase(file.showcase), signOff };
  } catch (e) {
    if (e instanceof Refused) {
      console.warn(e.message);
      return null;
    }
    throw e;
  }
}

/** Reads the file named by `SWANOMALY_SCIENCE_FILE`; unset, unreadable or not signed off: hidden. */
export function loadScience(path: string | undefined = process.env.SWANOMALY_SCIENCE_FILE) {
  if (!path) return null;
  try {
    if (statSync(path).size > LIMITS.bytes) return null;
    return visible(JSON.parse(readFileSync(path, "utf8")));
  } catch {
    console.warn("science file unreadable");
    return null;
  }
}

/** Whether a request path names the Science page, however it is written. */
export function isSciencePath(pathname: string): boolean {
  let decoded = pathname;
  try {
    decoded = decodeURIComponent(pathname);
  } catch {
    // Not valid percent-encoding: it names no page.
  }
  return decoded.replace(/\/+$/, "") === "/science";
}

/** The label of §4 of the discovery decision: confirmed only when all four criteria pass. */
export const label = (s: Showcase) =>
  CRITERIA.every(([k]) => s.criteria[k].passed) ? "Confirmed" : "Candidate, not confirmed";
