// React binding of @swanomaly/i18n: a provider that holds the locale and a hook for the translator.
"use client";

import { createContext, useContext, useMemo, type ReactNode } from "react";

import { createTranslator, DEFAULT_LOCALE, type Locale, type Translator } from "./index.ts";

const Context = createContext<Translator>(createTranslator(DEFAULT_LOCALE));

export function I18nProvider({ locale, children }: { locale: Locale; children: ReactNode }) {
  const t = useMemo(() => createTranslator(locale), [locale]);
  return <Context.Provider value={t}>{children}</Context.Provider>;
}

/** The translator of the nearest provider (English without one). */
export function useT(): Translator {
  return useContext(Context);
}
