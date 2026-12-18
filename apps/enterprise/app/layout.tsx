// Portal shell (§17.5): Parchment is the default theme, Ink is available. The theme script runs
// before paint with the request's CSP nonce, so there is no flash and no unsafe inline script.
import type { Metadata } from "next";
import { headers } from "next/headers";
import Link from "next/link";
import type { ReactNode } from "react";

import { EmbossDefs, Icon, Logo, ThemeToggle } from "@swanomaly/ui/react";

import { INSIGHT_LABEL, NAV } from "@/lib/format";

import "./globals.css";

export const metadata: Metadata = {
  title: { default: "Swanomaly Enterprise", template: "%s · Swanomaly Enterprise" },
  description: "Studies, campaigns, reports and datasets of your organisation.",
  robots: { index: false, follow: false },
};

/** Parchment unless the user chose Ink. */
const PORTAL_THEME = `(function(){try{var t=localStorage.getItem("theme");document.documentElement.dataset.theme=t==="ink"?"ink":"paper";}catch(e){document.documentElement.dataset.theme="paper";}})();`;

export default async function RootLayout({ children }: { children: ReactNode }) {
  const nonce = (await headers()).get("x-nonce") ?? undefined;
  return (
    <html lang="en" data-theme="paper" suppressHydrationWarning>
      <head>
        <script nonce={nonce} dangerouslySetInnerHTML={{ __html: PORTAL_THEME }} />
      </head>
      <body className="min-h-screen bg-bg text-text">
        <EmbossDefs />
        <a href="#main" className="sr-only focus:not-sr-only focus:p-8">
          Skip to content
        </a>
        <header className="border-b border-hairline bg-surface">
          <div className="mx-auto flex max-w-[1400px] flex-wrap items-center gap-16 px-16 py-12">
            <Link href="/" className="flex items-center">
              <Logo label="Enterprise" size="sm" />
            </Link>
            <span className="text-14 text-text-secondary">Enterprise</span>
            <div className="ml-auto">
              <ThemeToggle />
            </div>
          </div>
          <nav aria-label="Main" className="mx-auto flex max-w-[1400px] flex-wrap gap-12 px-16 pb-8 text-14">
            {NAV.map((n) => (
              <Link key={n.href} href={n.href} className="inline-flex items-center gap-4">
                <Icon name={n.icon} /> {n.label}
              </Link>
            ))}
          </nav>
        </header>
        <main id="main" className="mx-auto max-w-[1400px] px-16 py-24">
          {children}
        </main>
        <footer className="mx-auto max-w-[1400px] border-t border-hairline px-16 py-16 text-12 text-text-secondary">
          {INSIGHT_LABEL} Results of private studies are visible to your organisation only.
        </footer>
      </body>
    </html>
  );
}
