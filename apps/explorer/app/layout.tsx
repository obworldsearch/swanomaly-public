// Explorer shell (§17.2): skip link, the canvas of the 3D scenes, the bar with the six sections, the live tip, the search (Ctrl/Cmd + K
// opens the command palette) and the theme, then the page and a footer. The theme script runs before paint with the request's CSP
// nonce, so there is no flash and no unsafe inline script.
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
import { Dock, Frame, TopBar } from "@/components/Frame";
import { OfflineBanner } from "@/components/OfflineBanner";
import { Palette, SearchTrigger } from "@/components/Palette";
import { WaitingProvider } from "@/components/Phase";
import { ThemeSwitch } from "@/components/ThemeSwitch";
import { TipPill } from "@/components/TipPill";
import { publicApiBase } from "@/lib/api";
import { mainnetState } from "@/lib/mainnet";
import { discoveryUrl, ownOrigin, websiteUrl } from "@/lib/site";

import "./globals.css";
import "./shell.css";
import "./views.css";
import "./look.css";

export function generateMetadata(): Metadata {
  // Without a base, the preview image of a shared link would point at localhost.
  const origin = ownOrigin();
  return {
    metadataBase: new URL(origin),
    title: { default: "Swanomaly Explorer", template: "%s · Swanomaly Explorer" },
    description: "Public blocks, transactions and tables of the Swanomaly chain.",
    robots: { index: false, follow: false },
    openGraph: { type: "website", siteName: "Swanomaly" },
    twitter: { card: "summary_large_image" },
  };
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

const fontUrl = (f: string | { src: string }) => (typeof f === "string" ? f : f.src);

const FOOTER = [
  {
    title: "Chain",
    links: [
      { href: "/blocks", label: "Blocks" },
      { href: "/network", label: "Network" },
      { href: "/campaigns", label: "Campaigns" },
      { href: "/terminal", label: "Terminal" },
    ],
  },
  {
    title: "Coin",
    links: [
      { href: "/wallets", label: "Every address" },
      { href: "/supply", label: "Supply" },
      { href: "/miners", label: "Block winners" },
      { href: "/search", label: "Search" },
    ],
  },
  {
    title: "Work",
    links: [
      { href: "/mining", label: "Mining" },
      { href: "/tables", label: "Simulations" },
      { href: "/ai", label: "AI models" },
    ],
  },
  {
    title: "Research",
    links: [
      { href: "/research", label: "Overview" },
      { href: "/research/signals", label: "Star signals" },
      { href: "/research/results", label: "Results and failures" },
      { href: "/discoveries", label: "Discoveries" },
    ],
  },
] as const;

export default async function RootLayout({ children }: { children: ReactNode }) {
  const nonce = (await headers()).get("x-nonce") ?? undefined;
  const apiBase = publicApiBase();
  const website = websiteUrl();
  const discovery = discoveryUrl();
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
      <body className="ex-body has-dock">
        <EmbossDefs />
        <a href="#main" className="skip-link">
          Skip to content
        </a>
        <MainnetBanner initial={mainnet} />
        <WaitingProvider waiting={waiting}>
        <ChainProvider apiBase={apiBase}>
          <Frame>
          <TopBar
            brand={
              <Link href="/" className="v-bar__brand" aria-label="Swanomaly Explorer, overview">
                <Logo label="Explorer" size="sm" />
              </Link>
            }
            side={
              <>
                <TipPill waiting={waiting} />
                <SearchTrigger />
                <ThemeSwitch />
              </>
            }
          />
          <OfflineBanner waiting={waiting} />
          <main id="main" tabIndex={-1}>
            {children}
          </main>
          <footer className="v-foot">
            <div className="v-foot__grid">
              <div>
                <Logo label="Explorer" size="md" />
                <p className="v-dim v-small v-gap-s">Public chain data only. Every winning run is public: anyone can replay it.</p>
                {website ? (
                  <p className="v-small v-gap-s">
                    <a className="v-link" href={website}>
                      swanomaly.org <span aria-hidden="true">→</span>
                    </a>
                  </p>
                ) : null}
              </div>
              {FOOTER.map((col) => (
                <nav key={col.title} aria-labelledby={`f-${col.title.replaceAll(" ", "-")}`}>
                  <h2 id={`f-${col.title.replaceAll(" ", "-")}`}>{col.title}</h2>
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
            <div className="v-foot__base">
              <p>Read only: the explorer holds no keys and sends nothing to the chain.</p>
              <p>
                <a href={discovery}>Research files and open data</a>
              </p>
            </div>
          </footer>
          <Dock />
          </Frame>
          <Palette apiBase={apiBase} />
        </ChainProvider>
        </WaitingProvider>
      </body>
    </html>
  );
}
