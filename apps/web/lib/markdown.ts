// A small Markdown reader for the white paper: headings, paragraphs, rules, bullet and numbered lists, tables, and the inline forms
// **bold**, *italic* and `code`. It reads only this subset on purpose (no new dependency, no raw HTML: text is never passed to the page as markup).

export type Inline = { kind: "text" | "strong" | "em" | "code"; text: string };

export type Block =
  | { kind: "heading"; level: 1 | 2 | 3 | 4; id: string; inlines: Inline[] }
  | { kind: "paragraph"; inlines: Inline[] }
  | { kind: "rule" }
  | { kind: "list"; ordered: boolean; items: Inline[][] }
  | { kind: "table"; head: Inline[][]; rows: Inline[][][] };

/** The reading of one line of text into runs. An unmatched marker stays as plain text. */
export function parseInline(src: string): Inline[] {
  const out: Inline[] = [];
  const re = /(`[^`]+`)|(\*\*[^*]+\*\*)|(\*[^*\s][^*]*\*)/g;
  let last = 0;
  for (const m of src.matchAll(re)) {
    const at = m.index ?? 0;
    if (at > last) out.push({ kind: "text", text: src.slice(last, at) });
    const raw = m[0];
    if (m[1]) out.push({ kind: "code", text: raw.slice(1, -1) });
    else if (m[2]) out.push({ kind: "strong", text: raw.slice(2, -2) });
    else out.push({ kind: "em", text: raw.slice(1, -1) });
    last = at + raw.length;
  }
  if (last < src.length) out.push({ kind: "text", text: src.slice(last) });
  return out;
}

/** The anchor of a heading: lower case, letters and digits joined by hyphens ("6.6 Testnet program" gives "6-6-testnet-program"). */
export function slug(text: string): string {
  return text
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+|-+$/g, "");
}

const BULLET = /^[-*] +(.*)$/;
const NUMBERED = /^\d+\. +(.*)$/;
const HEADING = /^(#{1,4}) +(.*)$/;

function cells(line: string): string[] {
  return line
    .trim()
    .replace(/^\|/, "")
    .replace(/\|$/, "")
    .split("|")
    .map((c) => c.trim());
}

const isTableRule = (line: string) => /^\|?\s*:?-{3,}:?\s*(\|\s*:?-{3,}:?\s*)*\|?$/.test(line.trim());

export function parseMarkdown(src: string): Block[] {
  const lines = src.replace(/\r\n/g, "\n").split("\n");
  const blocks: Block[] = [];
  let i = 0;
  while (i < lines.length) {
    const line = lines[i] ?? "";
    if (line.trim() === "") {
      i += 1;
      continue;
    }
    if (/^-{3,}$/.test(line.trim())) {
      blocks.push({ kind: "rule" });
      i += 1;
      continue;
    }
    const h = HEADING.exec(line);
    if (h) {
      const text = (h[2] ?? "").trim();
      blocks.push({ kind: "heading", level: (h[1] ?? "#").length as 1 | 2 | 3 | 4, id: slug(text), inlines: parseInline(text) });
      i += 1;
      continue;
    }
    if (line.trim().startsWith("|") && isTableRule(lines[i + 1] ?? "")) {
      const head = cells(line).map(parseInline);
      i += 2;
      const rows: Inline[][][] = [];
      while (i < lines.length && (lines[i] ?? "").trim().startsWith("|")) {
        rows.push(cells(lines[i] ?? "").map(parseInline));
        i += 1;
      }
      blocks.push({ kind: "table", head, rows });
      continue;
    }
    const first = BULLET.exec(line) ?? NUMBERED.exec(line);
    if (first) {
      const ordered = NUMBERED.test(line);
      const marker = ordered ? NUMBERED : BULLET;
      const items: string[] = [];
      while (i < lines.length) {
        const cur = lines[i] ?? "";
        const m = marker.exec(cur);
        if (m) {
          items.push((m[1] ?? "").trim());
          i += 1;
        } else if (/^\s+\S/.test(cur) && items.length > 0) {
          items[items.length - 1] += ` ${cur.trim()}`;
          i += 1;
        } else break;
      }
      blocks.push({ kind: "list", ordered, items: items.map(parseInline) });
      continue;
    }
    const para: string[] = [];
    while (i < lines.length) {
      const cur = lines[i] ?? "";
      if (cur.trim() === "" || HEADING.test(cur) || BULLET.test(cur) || NUMBERED.test(cur) || /^-{3,}$/.test(cur.trim())) break;
      if (cur.trim().startsWith("|") && isTableRule(lines[i + 1] ?? "")) break;
      para.push(cur.trim());
      i += 1;
    }
    blocks.push({ kind: "paragraph", inlines: parseInline(para.join(" ")) });
  }
  return blocks;
}
