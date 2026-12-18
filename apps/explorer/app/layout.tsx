// Explorer shell (§17.2): skip link, sticky header with the navigation, the live tip, the search (Ctrl/Cmd + K opens the
// command palette) and the theme, then the page and a footer. The theme script runs before paint with the request's CSP
// nonce, so there is no flash and no unsafe inline script. The look is the public site's: same header, same footer feel,
// same layers and type.
import type { Metadata, Viewport } from "next";
import { headers } from "next/headers";
import Link from "next/link";
import type { ReactNode } from "react";

import { THEME_SCRIPT } from "@swanomaly/ui";
import { EmbossDefs, Logo } from "@swanomaly/ui/react";

import interLatin from "../../../packages/ui/node_modules/@fontsource-variable/inter/files/inter-latin-wght-normal.woff2";
import groteskLatin from "../../../packages/ui/node_modules/@fontsource-variable/space-grotesk/files/space-grotesk-latin-wght-normal.woff2";
import { ChainProvider } from "@/components/ChainProvider";
import { ExNav } from "@/components/ExNav";
import { OfflineBanner } from "@/components/OfflineBanner";
import { Palette, SearchTrigger } from "@/components/Palette";
import { ThemeSwitch } from "@/components/ThemeSwitch";
import { TipPill } from "@/components/TipPill";
import { publicApiBase } from "@/lib/api";

import "./globals.css";
import "./shell.css";
import "./views.css";

export const metadata: Metadata = {
  title: { default: "Swanomaly Explorer", template: "%s · Swanomaly Explorer" },
  description: "Public blocks, transactions and tables of the Swanomaly chain.",
  robots: { index: false, follow: false },
};

export const viewport: Viewport = {
  width: "device-width",
  initialScale: 1,
  colorScheme: "dark light",
  themeColor: [
    { media: "(prefers-color-scheme: dark)", color: "#0B0B0F" },
    { media: "(prefers-color-scheme: light)", color: "#F6F5F1" },
  ],
};

const fontUrl = (f: string | { src: string }) => (typeof f === "string" ? f : f.src);

const FOOTER = [
  {
    title: "Explore",
    links: [
      { href: "/", label: "Overview" },
      { href: "/blocks", label: "Blocks" },
      { href: "/tables", label: "Tables" },
    ],
  },
  {
    title: "Chain",
    links: [
      { href: "/network", label: "Network" },
      { href: "/miners", label: "Miners" },
      { href: "/supply", label: "Supply" },
      { href: "/ai", label: "AI" },
    ],
  },
  {
    title: "Verify",
    links: [
      { href: "/terminal", label: "Terminal" },
      { href: "/search", label: "Search" },
    ],
  },
] as const;

export default async function RootLayout({ children }: { children: ReactNode }) {
  const nonce = (await headers()).get("x-nonce") ?? undefined;
  const apiBase = publicApiBase();
  return (
    <html lang="en" data-theme="ink" suppressHydrationWarning>
      <head>
        <script nonce={nonce} dangerouslySetInnerHTML={{ __html: THEME_SCRIPT }} />
        {/* The two faces every page paints first: fetched with the stylesheet, so the text is not redrawn when they arrive. */}
        <link rel="preload" as="font" type="font/woff2" href={fontUrl(groteskLatin)} crossOrigin="anonymous" />
        <link rel="preload" as="font" type="font/woff2" href={fontUrl(interLatin)} crossOrigin="anonymous" />
      </head>
      <body className="ex-body">
        <EmbossDefs />
        <a href="#main" className="skip-link">
          Skip to content
        </a>
        <ChainProvider apiBase={apiBase}>
          <header className="ex-header">
            <div className="ex-hdr">
              <Link href="/" className="ex-brand">
                <Logo label="Explorer" size="sm" />
              </Link>
              <ExNav />
              <div className="ex-actions">
                <TipPill />
                <SearchTrigger />
                <ThemeSwitch />
              </div>
            </div>
          </header>
          <OfflineBanner />
          <main id="main" tabIndex={-1}>
            {children}
          </main>
          <footer className="ex-footer">
            <div className="ex-footer-grid">
              <div className="ex-footer-brand">
                <Link href="/" className="ex-brand">
                  <Logo label="Explorer" size="md" />
                </Link>
                <p>Public chain data only. Every winning attempt is public: anyone can replay it.</p>
              </div>
              {FOOTER.map((col) => (
                <nav key={col.title} aria-labelledby={`f-${col.title}`} className="ex-footer-col">
                  <h2 id={`f-${col.title}`}>{col.title}</h2>
                  <ul>
                    {col.links.map((l) => (
                      <li key={l.href}>
                        <Link href={l.href}>{l.label}</Link>
                      </li>
                    ))}
                  </ul>
                </nav>
              ))}
            </div>
            <div className="ex-footer-base">
              <p>Read only: the explorer holds no keys and sends nothing to the chain.</p>
            </div>
          </footer>
          <Palette apiBase={apiBase} />
        </ChainProvider>
      </body>
    </html>
  );
}
