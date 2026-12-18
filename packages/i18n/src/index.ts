// @swanomaly/i18n (ADR 0068): one catalog per locale, keyed by dotted message ids, in the ICU
// MessageFormat subset of ./format.ts. English is the only shipped locale (hard rule 7); the
// framework negotiates, falls back and checks catalogs so that a later locale needs only a file.

import { en } from "./catalogs/en.ts";
import { format, type Values } from "./format.ts";

export { format, parse, argumentNames, MessageSyntaxError, type Value, type Values } from "./format.ts";
export { en };

/** Message ids, from the English catalog (the source of truth). */
export type MessageKey = keyof typeof en;
/** A catalog: every id of the English catalog, translated. */
export type Catalog = Readonly<Record<MessageKey, string>>;

/** Shipped locales. */
export const LOCALES = ["en"] as const;
export type Locale = (typeof LOCALES)[number];
export const DEFAULT_LOCALE: Locale = "en";

const CATALOGS: Readonly<Record<Locale, Catalog>> = { en };

/** Text direction of a locale (every shipped locale is left to right). */
export function direction(_locale: Locale): "ltr" | "rtl" {
  return "ltr";
}

/**
 * Picks the shipped locale that best matches a list of BCP 47 tags (or an Accept-Language
 * header): exact match first, then the language alone, else the default.
 */
export function negotiate(requested: string | readonly string[] | null | undefined): Locale {
  const tags =
    typeof requested === "string"
      ? requested
          .split(",")
          .map((part) => {
            const [tag = "", ...params] = part.trim().split(";");
            const q = params.map((p) => p.trim()).find((p) => p.startsWith("q="));
            return { tag: tag.trim(), q: q ? Number(q.slice(2)) : 1 };
          })
          .filter((x) => x.tag && x.q > 0)
          .sort((a, b) => b.q - a.q)
          .map((x) => x.tag)
      : [...(requested ?? [])];
  for (const tag of tags) {
    const lower = tag.toLowerCase();
    const exact = LOCALES.find((l) => l === lower);
    if (exact) return exact;
    const language = LOCALES.find((l) => l === lower.split("-")[0]);
    if (language) return language;
  }
  return DEFAULT_LOCALE;
}

export type Translator = ((key: MessageKey, values?: Values) => string) & { locale: Locale };

/**
 * A translator for a locale. A message missing from a catalog falls back to English; a
 * formatting error (missing argument) falls back to the raw English text rather than breaking a
 * screen, and is reported once through `onError`.
 */
export function createTranslator(locale: Locale = DEFAULT_LOCALE, onError?: (e: Error) => void): Translator {
  const catalog = CATALOGS[locale];
  const reported = new Set<string>();
  const t = ((key: MessageKey, values?: Values) => {
    const message = catalog[key] ?? en[key];
    if (message === undefined) return key;
    try {
      return format(message, values, locale);
    } catch (e) {
      if (!reported.has(key)) {
        reported.add(key);
        onError?.(e instanceof Error ? e : new Error(String(e)));
      }
      return en[key] ?? key;
    }
  }) as Translator;
  t.locale = locale;
  return t;
}

/** The English translator, for server code and tests. */
export const t: Translator = createTranslator(DEFAULT_LOCALE);
