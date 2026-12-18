// A small ICU MessageFormat formatter (ADR 0068): arguments `{name}`, numbers `{n, number}`,
// plurals `{n, plural, =0 {…} one {…} other {…}}` with `#`, and selects
// `{kind, select, a {…} other {…}}`. Apostrophes quote braces as in ICU: `'{'` is a literal brace
// and `''` an apostrophe. Plural categories come from `Intl.PluralRules`, numbers from
// `Intl.NumberFormat`, so a new locale needs only a catalog.

export type Value = string | number | bigint;
export type Values = Readonly<Record<string, Value>>;

type Node =
  | { kind: "text"; text: string }
  | { kind: "arg"; name: string; style: "plain" | "number" }
  | { kind: "pound" }
  | { kind: "plural"; name: string; offset: number; cases: Map<string, Node[]> }
  | { kind: "select"; name: string; cases: Map<string, Node[]> };

export class MessageSyntaxError extends Error {
  constructor(message: string, source: string, at: number) {
    super(`${message} at ${at} in "${source}"`);
    this.name = "MessageSyntaxError";
  }
}

class Parser {
  private i = 0;
  private readonly src: string;
  constructor(src: string) {
    this.src = src;
  }

  parse(): Node[] {
    const nodes = this.nodes(false, false);
    if (this.i < this.src.length) this.fail("unexpected '}'");
    return nodes;
  }

  private fail(message: string): never {
    throw new MessageSyntaxError(message, this.src, this.i);
  }

  private nodes(inCase: boolean, inPlural: boolean): Node[] {
    const out: Node[] = [];
    let text = "";
    const flush = () => {
      if (text) out.push({ kind: "text", text });
      text = "";
    };
    while (this.i < this.src.length) {
      const c = this.src[this.i]!;
      if (c === "'") {
        const next = this.src[this.i + 1];
        if (next === "'") {
          text += "'";
          this.i += 2;
        } else if (next === "{" || next === "}" || (inPlural && next === "#")) {
          const end = this.src.indexOf("'", this.i + 1);
          if (end < 0) this.fail("unterminated quote");
          text += this.src.slice(this.i + 1, end);
          this.i = end + 1;
        } else {
          text += "'";
          this.i += 1;
        }
      } else if (c === "{") {
        flush();
        out.push(this.argument());
      } else if (c === "}") {
        if (!inCase) this.fail("unexpected '}'");
        break;
      } else if (c === "#" && inPlural) {
        flush();
        out.push({ kind: "pound" });
        this.i += 1;
      } else {
        text += c;
        this.i += 1;
      }
    }
    flush();
    return out;
  }

  private space(): void {
    while (this.i < this.src.length && /\s/.test(this.src[this.i]!)) this.i += 1;
  }

  private word(): string {
    this.space();
    const m = /^[^\s{},]+/.exec(this.src.slice(this.i));
    if (!m) this.fail("expected a name");
    this.i += m[0].length;
    this.space();
    return m[0];
  }

  private expect(c: string): void {
    this.space();
    if (this.src[this.i] !== c) this.fail(`expected '${c}'`);
    this.i += 1;
  }

  private argument(): Node {
    this.expect("{");
    const name = this.word();
    if (this.src[this.i] === "}") {
      this.i += 1;
      return { kind: "arg", name, style: "plain" };
    }
    this.expect(",");
    const type = this.word();
    if (type === "number") {
      this.expect("}");
      return { kind: "arg", name, style: "number" };
    }
    if (type !== "plural" && type !== "select") this.fail(`unknown argument type '${type}'`);
    this.expect(",");
    let offset = 0;
    const cases = new Map<string, Node[]>();
    for (;;) {
      this.space();
      if (this.src[this.i] === "}") {
        this.i += 1;
        break;
      }
      const key = this.word();
      if (type === "plural" && key.startsWith("offset:")) {
        offset = Number(key.slice(7));
        if (!Number.isInteger(offset)) this.fail("bad offset");
        continue;
      }
      if (cases.has(key)) this.fail(`duplicate case '${key}'`);
      this.expect("{");
      cases.set(key, this.nodes(true, type === "plural"));
      this.expect("}");
    }
    if (!cases.has("other")) this.fail("an 'other' case is required");
    return type === "plural" ? { kind: "plural", name, offset, cases } : { kind: "select", name, cases };
  }
}

const parsed = new Map<string, Node[]>();

/** Parses a message (cached); throws {@link MessageSyntaxError} on malformed input. */
export function parse(message: string): Node[] {
  let nodes = parsed.get(message);
  if (!nodes) {
    nodes = new Parser(message).parse();
    parsed.set(message, nodes);
  }
  return nodes;
}

/** Argument names a message uses (for catalog checks). */
export function argumentNames(message: string): Set<string> {
  const names = new Set<string>();
  const walk = (nodes: Node[]) => {
    for (const n of nodes) {
      if (n.kind === "arg") names.add(n.name);
      if (n.kind === "plural" || n.kind === "select") {
        names.add(n.name);
        for (const c of n.cases.values()) walk(c);
      }
    }
  };
  walk(parse(message));
  return names;
}

const numberFormats = new Map<string, Intl.NumberFormat>();
const pluralRules = new Map<string, Intl.PluralRules>();

function numberFormat(locale: string): Intl.NumberFormat {
  let f = numberFormats.get(locale);
  if (!f) {
    f = new Intl.NumberFormat(locale, { maximumFractionDigits: 20 });
    numberFormats.set(locale, f);
  }
  return f;
}

function pluralRule(locale: string): Intl.PluralRules {
  let r = pluralRules.get(locale);
  if (!r) {
    r = new Intl.PluralRules(locale);
    pluralRules.set(locale, r);
  }
  return r;
}

function asNumber(v: Value | undefined, name: string): number | bigint {
  if (typeof v === "number" || typeof v === "bigint") return v;
  if (typeof v === "string" && v.trim() !== "" && Number.isFinite(Number(v))) return Number(v);
  throw new TypeError(`argument '${name}' must be a number`);
}

function render(nodes: Node[], values: Values, locale: string, pound: string | null): string {
  let out = "";
  for (const n of nodes) {
    switch (n.kind) {
      case "text":
        out += n.text;
        break;
      case "pound":
        out += pound ?? "#";
        break;
      case "arg": {
        const v = values[n.name];
        if (v === undefined) throw new TypeError(`missing argument '${n.name}'`);
        out += n.style === "number" ? numberFormat(locale).format(asNumber(v, n.name)) : String(v);
        break;
      }
      case "plural": {
        const raw = asNumber(values[n.name], n.name);
        const exact = n.cases.get(`=${String(raw)}`);
        const shifted = typeof raw === "bigint" ? raw - BigInt(n.offset) : raw - n.offset;
        const category = pluralRule(locale).select(Number(shifted));
        const chosen = exact ?? n.cases.get(category) ?? n.cases.get("other")!;
        out += render(chosen, values, locale, numberFormat(locale).format(shifted));
        break;
      }
      case "select": {
        const v = values[n.name];
        if (v === undefined) throw new TypeError(`missing argument '${n.name}'`);
        out += render(n.cases.get(String(v)) ?? n.cases.get("other")!, values, locale, pound);
        break;
      }
    }
  }
  return out;
}

/** Formats an ICU message with its values in a locale. */
export function format(message: string, values: Values = {}, locale = "en"): string {
  return render(parse(message), values, locale, null);
}
