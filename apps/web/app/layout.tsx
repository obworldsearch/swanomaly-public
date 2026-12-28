// Website shell (§17.2): skip link, the canvas of the 3D scenes, the bar with its navigation and one call to action, the page, and a
// footer with every link group. A scene is always dark; the reading sections follow the reader's theme. The site is closed to search engines until the
// founder switches indexing on (SWANOMALY_ALLOW_INDEX=1).
import type { Metadata, Viewport } from "next";
import { headers } from "next/headers";
import Link from "next/link";
import type { ReactNode } from "react";

import { THEME_SCRIPT } from "@swanomaly/ui";
import { MainnetBanner } from "@swanomaly/ui/mainnet-banner";
import { EmbossDefs, Logo } from "@swanomaly/ui/react";

import interLatin from "../../../packages/ui/node_modules/@fontsource-variable/inter/files/inter-latin-wght-normal.woff2";
import groteskLatin from "../../../packages/ui/node_modules/@fontsource-variable/space-grotesk/files/space-grotesk-latin-wght-normal.woff2";
import { Frame } from "@/components/Frame";
import { MainShell } from "@/components/MainShell";
import { SiteNav, type Item } from "@/components/SiteNav";
import { ThemeSwitch } from "@/components/ThemeSwitch";
import { contact } from "@/lib/contact";
import { mainnetState } from "@/lib/mainnet";
import { FOOTER, NAV_MAIN, NAV_MORE, companion, indexingAllowed, linkTarget, siteOrigin, type NavLink } from "@/lib/site";

import "./globals.css";
import "./site.css";
import "./pages.css";
import "./wow.css";
import "./look.css";

const DESCRIPTION =
  "Swanomaly is a proof-of-work chain whose mining work is rare-scenario exploration in scientific simulations, and whose every block also trains a small AI on real public data. Every node replays the winning attempt and recomputes the training.";

export function generateMetadata(): Metadata {
  const allow = indexingAllowed();
  return {
    metadataBase: new URL(siteOrigin()),
    title: { default: "Swanomaly · Find the anomaly", template: "%s · Swanomaly" },
    description: DESCRIPTION,
    applicationName: "Swanomaly",
    robots: allow ? { index: true, follow: true } : { index: false, follow: false },
    // No title or description here: each page then gives its own to social previews.
    openGraph: { type: "website", siteName: "Swanomaly" },
    twitter: { card: "summary_large_image" },
    alternates: { canonical: "./" },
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

function toItem(l: NavLink): Item {
  return l.external ? { href: l.href, label: l.label, to: linkTarget(l.external, l.path) } : { href: l.href, label: l.label };
}

const fontUrl = (f: string | { src: string }) => (typeof f === "string" ? f : f.src);

export default async function RootLayout({ children }: { children: ReactNode }) {
  const nonce = (await headers()).get("x-nonce") ?? undefined;
  const social = contact();
  const mainnet = await mainnetState();
  return (
    <html lang="en" data-theme="ink" suppressHydrationWarning>
      <head>
        <script nonce={nonce} dangerouslySetInnerHTML={{ __html: THEME_SCRIPT }} />
        {/* The two faces every page paints first: fetched with the stylesheet, so the text is not redrawn when they arrive. */}
        <link rel="preload" as="font" type="font/woff2" href={fontUrl(groteskLatin)} crossOrigin="anonymous" />
        <link rel="preload" as="font" type="font/woff2" href={fontUrl(interLatin)} crossOrigin="anonymous" />
      </head>
      <body className="site-body">
        <EmbossDefs />
        <a href="#main" className="skip-link">
          Skip to content
        </a>
        <MainnetBanner initial={mainnet} />
        <Frame explorer={companion("explorer")}>
          <SiteNav
            brand={
              <Link href="/" className="v-bar__brand" aria-label="Swanomaly, home">
                <Logo size="sm" />
              </Link>
            }
            main={NAV_MAIN.map(toItem)}
            more={NAV_MORE.map(toItem)}
            cta={{ href: "/mine", label: "Start mining" }}
          >
            <ThemeSwitch />
          </SiteNav>
          <MainShell>{children}</MainShell>
          <footer className="v-foot">
            <div className="v-foot__grid">
              <div>
                <Logo size="md" />
                <p className="v-dim v-small v-gap-s">Mining that runs scientific simulations. Every attempt can be run again, by anyone, to check it.</p>
                {social.discord || social.x ? (
                  <p className="v-small v-gap-s w-social">
                    {social.discord ? (
                      <a className="v-link" href={social.discord} rel="noopener noreferrer">
                        Discord
                      </a>
                    ) : null}
                    {social.x ? (
                      <a className="v-link" href={social.x} rel="noopener noreferrer">
                        X
                      </a>
                    ) : null}
                  </p>
                ) : null}
              </div>
              {FOOTER.map((col) => (
                <nav key={col.title} aria-labelledby={`f-${col.title.replaceAll(" ", "-")}`}>
                  <h2 id={`f-${col.title.replaceAll(" ", "-")}`}>{col.title}</h2>
                  <ul role="list">
                    {col.links.map((l) => (
                      <li key={`${l.href}-${l.label}`}>
                        {l.external ? (
                          <a href={linkTarget(l.external, l.path)}>
                            {l.label} <span aria-hidden="true">↗</span>
                          </a>
                        ) : (
                          <Link href={l.href}>{l.label}</Link>
                        )}
                      </li>
                    ))}
                  </ul>
                </nav>
              ))}
            </div>
            <div className="v-foot__base">
              <p>Simulation-based insight. Not a real-world forecast. Nothing here is investment advice.</p>
              <p>Miners get their rewards and no right over any result; only the founder confirms a discovery.</p>
            </div>
          </footer>
        </Frame>
      </body>
    </html>
  );
}
