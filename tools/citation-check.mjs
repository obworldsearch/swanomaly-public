#!/usr/bin/env node
// Citation check for the Table Design Documents (founder rules, 2026-11-21). No reference is
// cited from memory: every entry of a TDD's reference list carries exactly one identifier, checked
// against an authoritative registry.
//
//   DOI  `10.xxxx/yyyy`   Crossref record must match the entry: first author's family name, year,
//                         title words, volume and pages (or article number). Mismatch = FAIL.
//   ISBN `978-…`          Books. Checksum must be valid (else FAIL). Open Library record, when it
//                         exists, must match the title (else FAIL). Always "manual check".
//   HDL  `prefix/suffix`  Theses and reports with a handle. Must resolve on hdl.handle.net
//                         (else FAIL). Always "manual check".
//   URL  <https://…>      Official report, dataset or standard on its institution's site. Must
//                         answer (404/410/DNS failure = FAIL; 401/403/429/5xx = warning).
//                         Always "manual check".
//
// Entries without a DOI must say "manual check" in their text, so the review checklist shows it;
// the founder verifies them by hand. A DOI mentioned anywhere else in a TDD must also be in its
// reference list.
//
// Entry format, inside a level-2 heading whose title contains "References":
//   - [Key] Authors, year: Title. Journal, volume(issue), first–last. DOI `10.xxxx/yyyy`
//   - [Key] Authors, year: Title. Edition. Publisher. ISBN `978-…` (manual check)
//
// Needs network access (api.crossref.org, openlibrary.org, hdl.handle.net, the official sites).
// Only the identifiers are sent. Exit code 0 when nothing fails, 1 otherwise.

import { readdirSync, readFileSync, statSync } from 'node:fs';
import { join, basename } from 'node:path';

const USER_AGENT = 'citation-check/1.0';
const TDD_NAME = /^[A-Z]{3}-\d{2}-v\d+\.md$/;
const ID_PATTERNS = [
  ['DOI', /\bDOI\s*`(10\.\d{4,9}\/[^`\s]+)`/gi],
  ['ISBN', /\bISBN\s*`([0-9Xx-]{10,17})`/gi],
  ['HDL', /\bHDL\s*`(\d[\d.]*\/[^`\s]+)`/gi],
  ['URL', /\bURL\s*<(https:\/\/[^>\s]+)>/gi],
];
// Outside the reference list a DOI is recognised in a code span or a doi.org link.
const DOI_ANYWHERE = /`(10\.\d{4,9}\/[^`\s]+)`|doi\.org\/(10\.\d{4,9}\/[^\s)\]>]+)/gi;
const TITLE_WORD_RATIO = 0.85;

function normalise(text) {
  return String(text)
    .normalize('NFKD')
    .replace(/[̀-ͯ]/g, '')
    .replace(/<[^>]+>/g, ' ')
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, ' ')
    .trim();
}

function words(text) {
  return normalise(text).split(' ').filter((w) => w.length >= 3);
}

function hasToken(entry, token) {
  const t = normalise(token);
  if (!t) return true;
  return ` ${normalise(entry)} `.includes(` ${t} `);
}

function titleProblem(entry, title) {
  const tw = words(title);
  const ew = new Set(words(entry));
  const found = tw.filter((w) => ew.has(w)).length;
  if (tw.length && found / tw.length < TITLE_WORD_RATIO) {
    return `title mismatch (${found}/${tw.length} words): "${String(title).replace(/\s+/g, ' ')}"`;
  }
  return null;
}

async function get(url, accept = 'application/json') {
  let last = '';
  for (let attempt = 0; attempt < 3; attempt += 1) {
    try {
      const res = await fetch(url, { headers: { 'User-Agent': USER_AGENT, Accept: accept }, redirect: 'follow' });
      if (res.status === 429 || res.status >= 500) {
        last = `HTTP ${res.status}`;
      } else {
        return { status: res.status, body: accept === 'application/json' && res.ok ? await res.json() : null };
      }
    } catch (e) {
      last = String(e.cause?.code || e.message || e);
    }
    await new Promise((r) => setTimeout(r, 1500 * (attempt + 1)));
  }
  // Keep the last 5xx/429 status: the report treats it as a warning, not a failure.
  const m = /^HTTP (\d+)$/.exec(last);
  return m ? { status: Number(m[1]), error: last } : { status: 0, error: last };
}

const cache = new Map();
async function cached(key, fn) {
  if (!cache.has(key)) cache.set(key, await fn());
  return cache.get(key);
}

// ---- DOI (Crossref) -------------------------------------------------------------------------

function years(m) {
  const out = new Set();
  for (const k of ['published-print', 'published-online', 'issued', 'published']) {
    const y = m[k]?.['date-parts']?.[0]?.[0];
    if (y) out.add(String(y));
  }
  return [...out];
}

async function checkDoi(entry, doi) {
  const r = await cached(`doi:${doi}`, () => get(`https://api.crossref.org/works/${encodeURIComponent(doi)}`));
  if (r.status === 404) return { fail: ['DOI not found on Crossref'] };
  if (r.status !== 200) return { fail: [`Crossref unreachable (${r.error || `HTTP ${r.status}`})`] };
  const m = r.body.message;
  const fail = [];
  const first = m.author?.[0];
  const family = first?.family || first?.name || '';
  // Every token of the family name must appear in the entry (short names such as "Li" count).
  const familyTokens = normalise(family).split(' ').filter(Boolean);
  const entryTokens = new Set(normalise(entry).split(' '));
  if (familyTokens.length && !familyTokens.every((t) => entryTokens.has(t))) {
    fail.push(`first author "${family}" not in entry`);
  }
  const ys = years(m);
  if (ys.length && !ys.some((y) => hasToken(entry, y))) fail.push(`year ${ys.join('/')} not in entry`);
  const t = titleProblem(entry, (m.title || [''])[0]);
  if (t) fail.push(t);
  if (m.volume && !hasToken(entry, m.volume)) fail.push(`volume ${m.volume} not in entry`);
  if (m.page) {
    for (const p of m.page.split(/[-–]/).filter(Boolean)) {
      if (!hasToken(entry, p)) fail.push(`page ${p} (of ${m.page}) not in entry`);
    }
  } else if (m['article-number'] && !hasToken(entry, m['article-number'])) {
    fail.push(`article number ${m['article-number']} not in entry`);
  }
  return { fail };
}

// ---- ISBN (checksum + Open Library) ---------------------------------------------------------

function isbnValid(raw) {
  const s = raw.replace(/-/g, '').toUpperCase();
  if (/^\d{13}$/.test(s)) {
    const sum = [...s].reduce((acc, c, i) => acc + Number(c) * (i % 2 ? 3 : 1), 0);
    return sum % 10 === 0;
  }
  if (/^\d{9}[\dX]$/.test(s)) {
    const sum = [...s].reduce((acc, c, i) => acc + (c === 'X' ? 10 : Number(c)) * (10 - i), 0);
    return sum % 11 === 0;
  }
  return false;
}

async function checkIsbn(entry, isbn) {
  if (!isbnValid(isbn)) return { fail: [`ISBN ${isbn} has an invalid checksum`] };
  const s = isbn.replace(/-/g, '');
  const r = await cached(`isbn:${s}`, () => get(`https://openlibrary.org/isbn/${s}.json`));
  if (r.status === 404) return { fail: [], warn: ['not in Open Library: verify by hand'] };
  if (r.status !== 200) return { fail: [], warn: [`Open Library unreachable (${r.error || `HTTP ${r.status}`}): verify by hand`] };
  const t = titleProblem(entry, r.body.title || '');
  const warn = [];
  const y = String(r.body.publish_date || '').match(/\d{4}/)?.[0];
  if (y && !hasToken(entry, y)) warn.push(`Open Library gives year ${y}`);
  return { fail: t ? [t] : [], warn };
}

// ---- Handle ---------------------------------------------------------------------------------

async function checkHdl(_entry, hdl) {
  const r = await cached(`hdl:${hdl}`, () => get(`https://hdl.handle.net/api/handles/${hdl}`));
  if (r.status === 200 && r.body?.responseCode === 1) return { fail: [] };
  if (r.status === 404 || r.body?.responseCode === 100) return { fail: [`handle ${hdl} not found`] };
  return { fail: [`handle resolver unreachable (${r.error || `HTTP ${r.status}`})`] };
}

// ---- Official URL ---------------------------------------------------------------------------

async function checkUrl(_entry, url) {
  const r = await cached(`url:${url}`, () => get(url, '*/*'));
  if (r.status >= 200 && r.status < 400) return { fail: [] };
  if ([401, 403, 429].includes(r.status) || r.status >= 500) {
    return { fail: [], warn: [`HTTP ${r.status}: the site blocks automated access, verify by hand`] };
  }
  return { fail: [`URL does not answer (${r.error || `HTTP ${r.status}`})`] };
}

const CHECKERS = { DOI: checkDoi, ISBN: checkIsbn, HDL: checkHdl, URL: checkUrl };

// ---- Document parsing -----------------------------------------------------------------------

function referenceSection(lines) {
  const start = lines.findIndex((l) => /^##\s.*References/i.test(l));
  if (start < 0) return null;
  let end = lines.length;
  for (let i = start + 1; i < lines.length; i += 1) {
    if (/^##\s/.test(lines[i])) {
      end = i;
      break;
    }
  }
  return { start, end };
}

function entries(lines, sec) {
  const out = [];
  for (let i = sec.start + 1; i < sec.end; i += 1) {
    if (/^- /.test(lines[i])) {
      const line = i + 1;
      let text = lines[i];
      while (i + 1 < sec.end && /^\s{2,}\S/.test(lines[i + 1])) {
        i += 1;
        text += ` ${lines[i].trim()}`;
      }
      out.push({ line, text });
    }
  }
  return out;
}

function identifiers(text) {
  const out = [];
  for (const [kind, re] of ID_PATTERNS) {
    for (const m of text.matchAll(re)) out.push({ kind, id: m[1] });
  }
  return out;
}

async function main() {
  const dir = process.argv[2] || 'docs/tdd';
  const files = readdirSync(dir)
    .filter((f) => f.endsWith('.md'))
    .map((f) => join(dir, f))
    .filter((f) => statSync(f).isFile())
    .sort();
  let failures = 0;
  let checked = 0;
  const manual = [];
  for (const file of files) {
    const lines = readFileSync(file, 'utf8').split(/\r?\n/);
    const sec = referenceSection(lines);
    if (!sec) {
      if (TDD_NAME.test(basename(file))) {
        console.log(`FAIL ${file}: no "References" section`);
        failures += 1;
      }
      continue;
    }
    const listed = new Set();
    for (const e of entries(lines, sec)) {
      const ids = identifiers(e.text);
      const where = `${file}:${e.line}`;
      if (ids.length !== 1) {
        console.log(`FAIL ${where}: entry needs exactly one of DOI \`…\`, ISBN \`…\`, HDL \`…\`, URL <…> (found ${ids.length})`);
        failures += 1;
        continue;
      }
      const { kind, id } = ids[0];
      if (kind === 'DOI') listed.add(id.toLowerCase());
      const res = await CHECKERS[kind](e.text, id);
      checked += 1;
      const fail = [...res.fail];
      if (kind !== 'DOI' && !/manual check/i.test(e.text)) fail.push('entries without a DOI must say "manual check"');
      const warn = res.warn || [];
      if (fail.length) {
        console.log(`FAIL ${where}: ${kind} ${id}: ${fail.join('; ')}`);
        failures += 1;
      } else if (kind === 'DOI') {
        console.log(`pass ${where}: DOI ${id}`);
      } else {
        console.log(`pass ${where}: ${kind} ${id} (manual check${warn.length ? `; ${warn.join('; ')}` : ''})`);
        manual.push(`${where}: ${kind} ${id}`);
      }
    }
    lines.forEach((l, i) => {
      if (i >= sec.start && i < sec.end) return;
      for (const m of l.matchAll(DOI_ANYWHERE)) {
        const doi = m[1] || m[2];
        if (!listed.has(doi.toLowerCase())) {
          console.log(`FAIL ${file}:${i + 1}: DOI ${doi} is cited outside the reference list`);
          failures += 1;
        }
      }
    });
  }
  if (manual.length) {
    console.log(`\nManual check by the founder (${manual.length}):`);
    for (const m of manual) console.log(`  ${m}`);
  }
  console.log(`citation-check: ${checked} references checked, ${manual.length} for manual check, ${failures} failure(s)`);
  process.exit(failures ? 1 : 0);
}

main();
