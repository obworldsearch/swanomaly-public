// The ledger of CONFIRMED discoveries: its closed schema, its canonical form and the text that is signed.
//
// A discovery is confirmed by the founder alone (ADR 0100). The explorer and the website have no database of them: they read ONE
// file, written by the founder, that carries the text he approved and two founder signatures over exactly that text. This module
// holds the part that needs no secret and no Node API (the schema and the canonical text); `verify.ts` checks the signatures.
//
// The schema is a closed list, like the Science page's: a field it does not know makes the whole file refused, so nothing that helps
// copy the project (a seed, a parameter, a raw series, a model internal) has a place to go. Every text is length limited. Only a
// confirmed discovery can be listed: a record that is not "passed", a source that holds a prior record, an expert from inside the
// project, all refuse the file. A ledger with no entry is valid and says so.

export const LEDGER_VERSION = 1;
/** Domain separation of what the founder keys sign: the same bytes can never mean anything else. */
export const SIGN_TAG = "swanomaly/v1/discovery-ledger";

/** A check that ran and passed, and where its run is recorded. */
export interface Check {
  result: "passed";
  record: string;
}
/** One catalogue, dataset or publication searched for a prior record. */
export interface Source {
  source: string;
  version_or_doi: string;
  licence: string;
  query: string;
  date: string;
  /** Always false in a confirmed entry: a prior record means no confirmation. */
  found_prior_record: false;
  result: string;
}
export interface Estimator {
  /** The estimator, in words: one that does not depend on which attempts won. */
  method: string;
  /** What is estimated. */
  quantity: string;
  unit: string;
  estimate: number;
  low: number;
  high: number;
  /** The interval's level, in words ("95 percent"). */
  level: string;
  /** The value the null baseline gives, in the same unit. */
  baseline: number;
  baseline_name: string;
}
export interface Proofs {
  plausible: { signed_tdd: string; known_cases: Check; real_data_check: Check; model_limits: Check };
  novel: { searched: Source[] };
  reproduced: {
    bit_exact: Check;
    second_implementation: { name: string; shares_no_stepping_code: true; time_step: string; same_event_class: true; record: string };
  };
  expert: {
    name: string;
    competence: string;
    outside_project: true;
    agreement: string;
    date: string;
    statement_kept: string;
    statement_sha256: string;
    confirms: true;
  };
}
export interface DiscoveryEntry {
  /** "Swanomaly Discovery #N": the order of confirmation, from 1, no gaps. */
  number: number;
  title: string;
  summary: string;
  confirmed_on: string;
  table: { code: string; id: number; version: number };
  /** The winning block the finding started from. */
  block: { height: number; hash: string };
  estimator: Estimator;
  proofs: Proofs;
  real_data_test: { dataset: string; written_before: true; rule: string; result: string; record: string; passed: true };
  /** What the finding does not show. */
  limits: string[];
  /** What was not checked. */
  not_checked: string[];
}
export interface Ledger {
  version: typeof LEDGER_VERSION;
  /** Which chain the ledger is about: a testnet ledger can never be shown as the mainnet's. */
  network: string;
  issued: string;
  entries: DiscoveryEntry[];
}
/** The file the founder hands over: the ledger and the signatures over it. */
export interface LedgerFile {
  ledger: Ledger;
  /** `<public key hex>:<signature hex>` lines, the format of the founder's signing tool. */
  signatures: string[];
}

export const LIMITS = { entries: 200, sources: 20, items: 12, short: 160, long: 1_200, bytes: 400_000, signatures: 8 };
/** The marker a test-only entry carries in its title; production refuses it (see `parseLedger`). */
export const FIXTURE_MARK = "FIXTURE";

export class Refused extends Error {}
// The place only, never the value: the text is private until the founder has signed it.
const refuse = (where: string): never => {
  throw new Refused(`discovery ledger refused at ${where}`);
};

function record(v: unknown, where: string, keys: readonly string[]): Record<string, unknown> {
  if (typeof v !== "object" || v === null || Array.isArray(v)) return refuse(where);
  const o = v as Record<string, unknown>;
  const found = Object.keys(o);
  if (found.length !== keys.length || !found.every((k) => keys.includes(k))) return refuse(`${where} (its fields)`);
  return o;
}
const text = (v: unknown, where: string, max: number = LIMITS.long): string =>
  typeof v === "string" && v.trim() !== "" && v.length <= max && !/[\u0000-\u0008\u000b\u000c\u000e-\u001f]/.test(v) ? v : refuse(where);
const date = (v: unknown, where: string): string => {
  if (typeof v !== "string" || !/^\d{4}-\d{2}-\d{2}$/.test(v)) return refuse(where);
  const d = new Date(`${v}T00:00:00Z`);
  return Number.isNaN(d.getTime()) || d.toISOString().slice(0, 10) !== v ? refuse(where) : v;
};
const hex = (v: unknown, where: string, bytes: number): string =>
  typeof v === "string" && v.length === bytes * 2 && /^[0-9a-f]+$/.test(v) ? v : refuse(where);
const uint = (v: unknown, where: string, max = Number.MAX_SAFE_INTEGER): number =>
  typeof v === "number" && Number.isSafeInteger(v) && v >= 0 && v <= max ? v : refuse(where);
const finite = (v: unknown, where: string): number => (typeof v === "number" && Number.isFinite(v) ? v : refuse(where));
const yes = (v: unknown, where: string): true => (v === true ? true : refuse(where));
function list<T>(v: unknown, where: string, min: number, max: number, item: (x: unknown, at: string) => T): T[] {
  if (!Array.isArray(v) || v.length < min || v.length > max) return refuse(`${where} (${min} to ${max} entries)`);
  return v.map((x, i) => item(x, `${where}[${i}]`));
}

function check(v: unknown, where: string): Check {
  const o = record(v, where, ["result", "record"]);
  if (o.result !== "passed") return refuse(`${where}.result`);
  return { result: "passed", record: text(o.record, `${where}.record`, LIMITS.short) };
}

function entry(v: unknown, where: string): DiscoveryEntry {
  const o = record(v, where, ["number", "title", "summary", "confirmed_on", "table", "block", "estimator", "proofs", "real_data_test", "limits", "not_checked"]);
  const t = record(o.table, `${where}.table`, ["code", "id", "version"]);
  const b = record(o.block, `${where}.block`, ["height", "hash"]);
  const e = record(o.estimator, `${where}.estimator`, ["method", "quantity", "unit", "estimate", "low", "high", "level", "baseline", "baseline_name"]);
  const p = record(o.proofs, `${where}.proofs`, ["plausible", "novel", "reproduced", "expert"]);
  const pa = record(p.plausible, `${where}.proofs.plausible`, ["signed_tdd", "known_cases", "real_data_check", "model_limits"]);
  const pb = record(p.novel, `${where}.proofs.novel`, ["searched"]);
  const pc = record(p.reproduced, `${where}.proofs.reproduced`, ["bit_exact", "second_implementation"]);
  const si = record(pc.second_implementation, `${where}.proofs.reproduced.second_implementation`, ["name", "shares_no_stepping_code", "time_step", "same_event_class", "record"]);
  const pd = record(p.expert, `${where}.proofs.expert`, ["name", "competence", "outside_project", "agreement", "date", "statement_kept", "statement_sha256", "confirms"]);
  const r = record(o.real_data_test, `${where}.real_data_test`, ["dataset", "written_before", "rule", "result", "record", "passed"]);
  const estimate = finite(e.estimate, `${where}.estimator.estimate`);
  const low = finite(e.low, `${where}.estimator.low`);
  const high = finite(e.high, `${where}.estimator.high`);
  if (!(low <= estimate && estimate <= high)) refuse(`${where}.estimator (low <= estimate <= high)`);
  const confirmed_on = date(o.confirmed_on, `${where}.confirmed_on`);
  const expertDate = date(pd.date, `${where}.proofs.expert.date`);
  if (expertDate > confirmed_on) refuse(`${where}.proofs.expert.date (after the confirmation)`);
  return {
    number: uint(o.number, `${where}.number`, 1_000_000),
    title: text(o.title, `${where}.title`, LIMITS.short),
    summary: text(o.summary, `${where}.summary`),
    confirmed_on,
    table: { code: text(t.code, `${where}.table.code`, 16), id: uint(t.id, `${where}.table.id`, 0xffff_ffff), version: uint(t.version, `${where}.table.version`, 0xffff) },
    block: { height: uint(b.height, `${where}.block.height`), hash: hex(b.hash, `${where}.block.hash`, 32) },
    estimator: {
      method: text(e.method, `${where}.estimator.method`),
      quantity: text(e.quantity, `${where}.estimator.quantity`, LIMITS.short),
      unit: text(e.unit, `${where}.estimator.unit`, 40),
      estimate,
      low,
      high,
      level: text(e.level, `${where}.estimator.level`, 40),
      baseline: finite(e.baseline, `${where}.estimator.baseline`),
      baseline_name: text(e.baseline_name, `${where}.estimator.baseline_name`, LIMITS.short),
    },
    proofs: {
      plausible: {
        signed_tdd: text(pa.signed_tdd, `${where}.proofs.plausible.signed_tdd`, LIMITS.short),
        known_cases: check(pa.known_cases, `${where}.proofs.plausible.known_cases`),
        real_data_check: check(pa.real_data_check, `${where}.proofs.plausible.real_data_check`),
        model_limits: check(pa.model_limits, `${where}.proofs.plausible.model_limits`),
      },
      novel: {
        searched: list(pb.searched, `${where}.proofs.novel.searched`, 1, LIMITS.sources, (x, at) => {
          const s = record(x, at, ["source", "version_or_doi", "licence", "query", "date", "found_prior_record", "result"]);
          if (s.found_prior_record !== false) return refuse(`${at}.found_prior_record`);
          const day = date(s.date, `${at}.date`);
          if (day > confirmed_on) return refuse(`${at}.date (after the confirmation)`);
          return {
            source: text(s.source, `${at}.source`, LIMITS.short),
            version_or_doi: text(s.version_or_doi, `${at}.version_or_doi`, LIMITS.short),
            licence: text(s.licence, `${at}.licence`, LIMITS.short),
            query: text(s.query, `${at}.query`),
            date: day,
            found_prior_record: false as const,
            result: text(s.result, `${at}.result`),
          };
        }),
      },
      reproduced: {
        bit_exact: check(pc.bit_exact, `${where}.proofs.reproduced.bit_exact`),
        second_implementation: {
          name: text(si.name, `${where}.proofs.reproduced.second_implementation.name`, LIMITS.short),
          shares_no_stepping_code: yes(si.shares_no_stepping_code, `${where}.proofs.reproduced.second_implementation.shares_no_stepping_code`),
          time_step: text(si.time_step, `${where}.proofs.reproduced.second_implementation.time_step`),
          same_event_class: yes(si.same_event_class, `${where}.proofs.reproduced.second_implementation.same_event_class`),
          record: text(si.record, `${where}.proofs.reproduced.second_implementation.record`, LIMITS.short),
        },
      },
      expert: {
        name: text(pd.name, `${where}.proofs.expert.name`, LIMITS.short),
        competence: text(pd.competence, `${where}.proofs.expert.competence`),
        outside_project: yes(pd.outside_project, `${where}.proofs.expert.outside_project`),
        agreement: text(pd.agreement, `${where}.proofs.expert.agreement`, LIMITS.short),
        date: expertDate,
        statement_kept: text(pd.statement_kept, `${where}.proofs.expert.statement_kept`, LIMITS.short),
        statement_sha256: hex(pd.statement_sha256, `${where}.proofs.expert.statement_sha256`, 32),
        confirms: yes(pd.confirms, `${where}.proofs.expert.confirms`),
      },
    },
    real_data_test: {
      dataset: text(r.dataset, `${where}.real_data_test.dataset`),
      written_before: yes(r.written_before, `${where}.real_data_test.written_before`),
      rule: text(r.rule, `${where}.real_data_test.rule`),
      result: text(r.result, `${where}.real_data_test.result`),
      record: text(r.record, `${where}.real_data_test.record`, LIMITS.short),
      passed: yes(r.passed, `${where}.real_data_test.passed`),
    },
    // A finding without its limits is not shown.
    limits: list(o.limits, `${where}.limits`, 1, LIMITS.items, (x, at) => text(x, at)),
    not_checked: list(o.not_checked, `${where}.not_checked`, 1, LIMITS.items, (x, at) => text(x, at)),
  };
}

export interface ParseOptions {
  /** The network the page serves; a ledger for another one is refused. */
  network: string;
  /** Tests and screenshots only: lets entries marked FIXTURE through. Production never sets it. */
  allowFixture?: boolean;
}

/** Checks a ledger's shape and its rules. Throws `Refused` (with the place, never the value). */
export function parseLedger(v: unknown, options: ParseOptions): Ledger {
  const o = record(v, "ledger", ["version", "network", "issued", "entries"]);
  if (o.version !== LEDGER_VERSION) refuse("version");
  if (o.network !== options.network) refuse("network");
  const entries = list(o.entries, "entries", 0, LIMITS.entries, (x, at) => entry(x, at));
  entries.forEach((e, i) => {
    if (e.number !== i + 1) refuse(`entries[${i}].number (they run 1, 2, 3 without gaps)`);
    if (!options.allowFixture && e.title.startsWith(FIXTURE_MARK)) refuse(`entries[${i}].title (a test entry)`);
  });
  return { version: LEDGER_VERSION, network: options.network, issued: date(o.issued, "issued"), entries };
}

/** JSON with every object's keys sorted, so the signed text depends on the content only. */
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

/** The exact text the founder keys sign: the tag, a line break, then the canonical ledger. */
export const signedText = (ledger: unknown): string => `${SIGN_TAG}\n${canonical(ledger)}`;

/** Splits `<public key hex>:<signature hex>`; null when it is not that. */
export function splitSignature(line: unknown): { key: string; signature: string } | null {
  if (typeof line !== "string") return null;
  const m = /^([0-9a-f]{64}):([0-9a-f]{128})$/.exec(line.trim());
  return m ? { key: m[1]!, signature: m[2]! } : null;
}

export const entryHref = (base: string, number: number) => `${base.replace(/\/$/, "")}/${number}`;

/** `/discoveries/<n>` takes a plain positive number and nothing else. */
export function entryNumber(segment: string): number | null {
  return /^[1-9]\d{0,6}$/.test(segment) ? Number(segment) : null;
}
