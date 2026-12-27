// Explorer shell (§17.2): skip link, sticky header with the navigation, the live tip, the search (Ctrl/Cmd + K opens the
// command palette) and the theme, then the page and a footer. The theme script runs before paint with the request's CSP
// nonce, so there is no flash and no unsafe inline script. The look is the public site's: same header, same footer feel,
// same layers and type.
import type { Metadata, Viewport } from "next";
import { headers } from "next/headers";
import Link from "next/link";
import type { ReactNode } from "react";

import { THEME_SCRIPT } from "@swanomaly/ui";
import { MainnetBanner } from "@swanomaly/ui/mainnet-banner";
import { EmbossDefs, Logo } from "@swanomaly/ui/react";

import interLatin from "../../../packages/ui/node_modules/@fontsource-variable/inter/files/inter-latin-wght-normal.woff2";
import groteskLatin from "../../../packages/ui/node_modules/@fontsource-variable/space-grotesk/files/space-grotesk-latin-wght-normal.woff2";
import { ChainProvider } from "@/components/ChainProvider";
import { ExNav } from "@/components/ExNav";
import { OfflineBanner } from "@/components/OfflineBanner";
import { Palette, SearchTrigger } from "@/components/Palette";
import { WaitingProvider } from "@/components/Phase";
import { ThemeSwitch } from "@/components/ThemeSwitch";
import { TipPill } from "@/components/TipPill";
import { publicApiBase } from "@/lib/api";
import { mainnetState } from "@/lib/mainnet";

import "./globals.css";
import "./shell.css";
import "./views.css";

export function generateMetadata(): Metadata {
  // Without a base, the preview image of a shared link would point at localhost.
  const origin = ownOrigin("SWANOMALY_EXPLORER_URL", "explorer", "http://localhost:3100");
  return {
    metadataBase: new URL(origin),
    title: { default: "Swanomaly Explorer", template: "%s · Swanomaly Explorer" },
    description: "Public blocks, transactions and tables of the Swanomaly chain.",
    robots: { index: false, follow: false },
    openGraph: { type: "website", siteName: "Swanomaly" },
    twitter: { card: "summary_large_image" },
  };
}

/** This application's own address: the explicit variable, else its name under the domain of the public API. */
function ownOrigin(variable: string, name: string, local: string): string {
  const explicit = process.env[variable];
  if (explicit) return explicit.replace(/\/$/, "");
  const domain = /^https:\/\/api\.([a-z0-9.-]+)\/?$/i.exec(publicApiBase())?.[1];
  return domain ? `https://${name}.${domain}` : local;
}

export const viewport: Viewport = {
  width: "device-width",
  initialScale: 1,
  colorScheme: "dark light",
  themeColor: [
    { media: "(prefers-color-scheme: dark)", color: "#0B0B0F" },
    { media: "(prefers-color-scheme: light)", color: "#F6F5F1" },
  ],
};

/** The project's website: SWANOMALY_SITE_URL, else the domain of the public API (`https://api.<domain>`). Null on a local machine: no link. */
function websiteUrl(apiBase: string): string | null {
  const domain = /^https:\/\/api\.([a-z0-9.-]+)\/?$/i.exec(apiBase)?.[1];
  return process.env.SWANOMALY_SITE_URL?.replace(/\/$/, "") ?? (domain ? `https://${domain}` : null);
}

/** The public scientific Discovery Explorer (read only): the variable, else the name under the same domain. */
function discoveryUrl(apiBase: string): string {
  const domain = /^https:\/\/api\.([a-z0-9.-]+)\/?$/i.exec(apiBase)?.[1] ?? "swanomaly.org";
  return process.env.SWANOMALY_DISCOVERY_URL?.replace(/\/$/, "") ?? `https://discovery.${domain}`;
}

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
      { href: "/campaigns", label: "Campaigns" },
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
  const website = websiteUrl(apiBase);
  const discovery = discoveryUrl(apiBase);
  const mainnet = await mainnetState();
  const waiting = !mainnet.live;
  return (
    <html lang="en" data-theme="ink" data-waiting={waiting ? "" : undefined} suppressHydrationWarning>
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
        <MainnetBanner initial={mainnet} />
        <WaitingProvider waiting={waiting}>
        <ChainProvider apiBase={apiBase}>
          <header className="ex-header">
            <div className="ex-hdr">
              <Link href="/" className="ex-brand">
                <Logo label="Explorer" size="sm" />
              </Link>
              <ExNav discovery={discovery} />
              <div className="ex-actions">
                <TipPill waiting={waiting} />
                <SearchTrigger />
                <ThemeSwitch />
              </div>
            </div>
          </header>
          <OfflineBanner waiting={waiting} />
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
              <p>
                <a href={discovery}>Discovery Explorer: the scientific results ↗</a>
              </p>
              {website ? (
                <p>
                  <a href={website}>Swanomaly website</a>
                </p>
              ) : null}
            </div>
          </footer>
          <Palette apiBase={apiBase} />
        </ChainProvider>
        </WaitingProvider>
      </body>
    </html>
  );
}
