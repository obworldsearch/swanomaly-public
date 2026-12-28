// The command palette's brain (Ctrl/Cmd + K): what a query means and which results to offer, in order. Pure
// functions: the dialog only renders what this returns. Results cover a height, a block hash, a transaction id,
// an address, a table code, plus fuzzy matches on tables and pages.
import { FAMILY_NAMES } from "@swanomaly/ui";

import { familyOfTable } from "./activity.ts";
import { classify, short } from "./format.ts";

export type EntryKind = "block" | "transaction" | "address" | "table" | "page" | "recent";

export interface Entry {
  /** Stable id: the option's DOM id and the React key. */
  id: string;
  kind: EntryKind;
  label: string;
  /** Second line: what the result is. */
  hint: string;
  href: string;
  /** Monospace label (hashes and addresses). */
  mono?: boolean;
  /** The family colour class of a table result. */
  fam?: string;
  /** Section heading the result sits under. */
  group: string;
}

export interface PaletteTable {
  table_id: number;
  code: string;
  name: string;
  family: string;
}

export interface PaletteContext {
  tables: readonly PaletteTable[];
  /** Heights the page knows, newest first. */
  recent: readonly number[];
  /** The newest height known, or null when none is. */
  tip: number | null;
  /** What a lookup said about a 64-hex value: a block, a transaction, or neither. Unset while it is unknown. */
  resolved?: "block" | "transaction" | "none" | undefined;
}

export const PAGES: readonly { label: string; href: string; hint: string; words: string }[] = [
  { label: "Overview", href: "/", hint: "The chain in seven screens, live", words: "home dashboard live" },
  { label: "Blocks", href: "/blocks", hint: "The whole chain, every block and its pulse", words: "chain list difficulty" },
  { label: "Wallets", href: "/wallets", hint: "Every address and its balance", words: "addresses accounts holders rich list balance" },
  { label: "Mining", href: "/mining", hint: "The simulations, how a block is won, who wins", words: "mine simulations hashrate download" },
  { label: "AI", href: "/ai", hint: "Models trained by every block and their public score", words: "model training score brier accuracy learning" },
  { label: "Research", href: "/research", hint: "Seven subjects on public data, failures included", words: "science studies stars exoplanets cyclones" },
  { label: "Star signals", href: "/research/signals", hint: "Every dip found in the light of the searched stars", words: "tess tic transit planet" },
  { label: "Research results", href: "/research/results", hint: "Results and failures of every study", words: "findings failures levels" },
  { label: "Dated forecasts", href: "/research/forecasts", hint: "Said before the event, scored after", words: "predictions" },
  { label: "Participation", href: "/research/participation", hint: "Volunteer computing for the research", words: "volunteer tasks" },
  { label: "Data sources", href: "/research/sources", hint: "Every public file used and its licence", words: "provenance licence credit" },
  { label: "Method", href: "/research/method", hint: "How a study is run", words: "protocol controls" },
  { label: "Discoveries", href: "/discoveries", hint: "Four proofs, a signature, and the ledger", words: "ledger proof confirmed" },
  { label: "Tables", href: "/tables", hint: "The registry of simulations", words: "registry science families" },
  { label: "Network", href: "/network", hint: "Block time, difficulty and share rate", words: "difficulty hashrate peers" },
  { label: "Miners", href: "/miners", hint: "Who won the latest blocks", words: "winners rewards ranking leaderboard" },
  { label: "Supply", href: "/supply", hint: "Circulating, locked and burned amounts", words: "tokenomics coin swnm burned vesting" },
  { label: "Campaigns", href: "/campaigns", hint: "Sponsorships that are running", words: "sponsor weight" },
  { label: "Terminal", href: "/terminal", hint: "Read-only commands and in-browser block checks", words: "verify command console" },
];

const MOST_PER_GROUP = 6;
const MOST_RESULTS = 12;

/**
 * How well `text` matches `query`, 0 for no match: exact 100, prefix 80, start of a word 60, anywhere 40, letters in
 * order (a subsequence) 10 to 30 by how tight they are. Case and accents do not matter.
 */
export function fuzzyScore(query: string, text: string): number {
  const q = normalise(query);
  const t = normalise(text);
  if (!q) return 0;
  if (t === q) return 100;
  if (t.startsWith(q)) return 80;
  if (t.split(/[^a-z0-9]+/).some((w) => w.startsWith(q))) return 60;
  if (t.includes(q)) return 40;
  let at = 0;
  let first = -1;
  let last = -1;
  for (const ch of q) {
    const i = t.indexOf(ch, at);
    if (i < 0) return 0;
    if (first < 0) first = i;
    last = i;
    at = i + 1;
  }
  const span = last - first + 1;
  const slack = span - q.length;
  return q.length >= 3 && slack <= Math.max(1, Math.floor(q.length / 2)) ? 30 - slack * 4 : 0;
}

const normalise = (s: string) => s.normalize("NFKD").replace(/[̀-ͯ]/g, "").toLowerCase().trim();

/** Best score of several texts. */
const best = (query: string, texts: readonly string[]) => Math.max(0, ...texts.map((t) => fuzzyScore(query, t)));

/** Items that match, best first; equal scores keep their input order. */
export function rank<T>(query: string, items: readonly T[], texts: (item: T) => readonly string[]): T[] {
  return items
    .map((item, order) => ({ item, order, score: best(query, texts(item)) }))
    .filter((x) => x.score > 0)
    .sort((a, b) => b.score - a.score || a.order - b.order)
    .map((x) => x.item);
}

const blockEntry = (height: number, hint: string, group = "Go to"): Entry => ({
  id: `block-${height}`,
  kind: "block",
  label: `Block ${height.toLocaleString("en-US")}`,
  hint,
  href: `/block/${height}`,
  group,
});

function tableEntry(t: PaletteTable, group = "Tables"): Entry {
  return {
    id: `table-${t.table_id}`,
    kind: "table",
    label: `${t.code} ${t.name}`,
    hint: FAMILY_NAMES[t.family] ?? t.family,
    href: `/tables/${t.code}`,
    fam: familyOfTable(t.table_id) ? `fam-${familyOfTable(t.table_id)?.group}` : "fam-none",
    group,
  };
}

/** What to offer for a query. An empty query offers the latest blocks and the pages. */
export function buildResults(raw: string, ctx: PaletteContext): Entry[] {
  const q = raw.trim();
  const out: Entry[] = [];
  if (!q) {
    if (ctx.tip !== null) out.push(blockEntry(ctx.tip, "The latest block", "Latest"));
    for (const h of ctx.recent.filter((x) => x !== ctx.tip).slice(0, 4)) out.push(blockEntry(h, "Recent block", "Latest"));
    for (const p of PAGES) out.push({ id: `page-${p.href}`, kind: "page", label: p.label, hint: p.hint, href: p.href, group: "Pages" });
    return out.slice(0, MOST_RESULTS + PAGES.length);
  }

  const kind = classify(q);
  if (kind.kind === "height") {
    const ahead = ctx.tip !== null && kind.value > ctx.tip;
    out.push(blockEntry(kind.value, ahead ? "Not mined yet: above the current tip" : "Block height"));
    // Heights the page knows that start with the digits typed.
    const digits = String(kind.value);
    for (const h of ctx.recent) {
      if (h !== kind.value && String(h).startsWith(digits) && out.length < 5) out.push(blockEntry(h, "Recent block"));
    }
  } else if (kind.kind === "hash") {
    const block: Entry = { id: "hash-block", kind: "block", label: short(kind.value, 10), mono: true, hint: "Open as a block hash", href: `/block/${kind.value}`, group: "Go to" };
    const tx: Entry = { id: "hash-tx", kind: "transaction", label: short(kind.value, 10), mono: true, hint: "Open as a transaction id", href: `/tx/${kind.value}`, group: "Go to" };
    if (ctx.resolved === "block") out.push({ ...block, hint: "Block hash, found" });
    else if (ctx.resolved === "transaction") out.push({ ...tx, hint: "Transaction id, found" });
    else if (ctx.resolved === "none") out.push({ ...block, hint: "Nothing found with this hash yet", href: `/search?q=${kind.value}` });
    else out.push(block, tx);
  } else if (kind.kind === "address") {
    out.push({ id: "address", kind: "address", label: short(kind.value, 12), mono: true, hint: "Address", href: `/address/${kind.value}`, group: "Go to" });
  } else if (kind.kind === "table") {
    const hit = ctx.tables.find((t) => t.code === kind.value);
    if (hit) out.push(tableEntry(hit, "Go to"));
    else out.push({ id: `table-${kind.value}`, kind: "table", label: kind.value, hint: "Table code, not in the registry", href: `/tables/${kind.value}`, group: "Go to" });
  }

  const seen = new Set(out.map((e) => e.id));
  const tables = rank(q, ctx.tables, (t) => [t.code, t.name, FAMILY_NAMES[t.family] ?? t.family, t.family])
    .map((t) => tableEntry(t))
    .filter((e) => !seen.has(e.id))
    .slice(0, MOST_PER_GROUP);
  const pages = rank(q, PAGES, (p) => [p.label, p.words])
    .map((p): Entry => ({ id: `page-${p.href}`, kind: "page", label: p.label, hint: p.hint, href: p.href, group: "Pages" }))
    .slice(0, 3);
  return [...out, ...tables, ...pages].slice(0, MOST_RESULTS);
}

/** Moves the highlighted option by `delta` and wraps around; with no option highlighted, forward starts at the first and back at the last. */
export function moveActive(current: number, delta: number, count: number): number {
  if (count <= 0) return -1;
  if (current < 0) return delta >= 0 ? 0 : count - 1;
  return (current + delta + count) % count;
}
