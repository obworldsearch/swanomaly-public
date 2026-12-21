// Website shell (§17.2): skip link, notice bar, sticky header with its navigation and one call to action,
// the page, and a footer with every link group. Both themes come from the design tokens; the shell sets
// layers and hairlines only, so pages keep their own content. The site is closed to search engines until the
// founder switches indexing on (SWANOMALY_ALLOW_INDEX=1).
import type { Metadata, Viewport } from "next";
import { headers } from "next/headers";
import Link from "next/link";
import type { ReactNode } from "react";

import { THEME_SCRIPT } from "@swanomaly/ui";
import { EmbossDefs, Logo } from "@swanomaly/ui/react";

import interLatin from "../../../packages/ui/node_modules/@fontsource-variable/inter/files/inter-latin-wght-normal.woff2";
import groteskLatin from "../../../packages/ui/node_modules/@fontsource-variable/space-grotesk/files/space-grotesk-latin-wght-normal.woff2";
import { MainShell } from "@/components/MainShell";
import { SiteNav, type Item } from "@/components/SiteNav";
import { ThemeSwitch } from "@/components/ThemeSwitch";
import { contact } from "@/lib/contact";
import { FOOTER, MAINNET_LIVE, NAV_MAIN, NAV_MORE, indexingAllowed, linkTarget, siteOrigin, type NavLink } from "@/lib/site";

import "./globals.css";
import "./site.css";
import "./pages.css";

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
    openGraph: { type: "website", siteName: "Swanomaly", title: "Swanomaly · Find the anomaly", description: DESCRIPTION },
    twitter: { card: "summary_large_image", title: "Swanomaly · Find the anomaly", description: DESCRIPTION },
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
  return l.external ? { href: l.href, label: l.label, to: linkTarget(l.external) } : { href: l.href, label: l.label };
}

const fontUrl = (f: string | { src: string }) => (typeof f === "string" ? f : f.src);

export default async function RootLayout({ children }: { children: ReactNode }) {
  const nonce = (await headers()).get("x-nonce") ?? undefined;
  const social = contact();
  const main = NAV_MAIN.map(toItem);
  const more = NAV_MORE.map(toItem);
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
        <div className="announce" role="region" aria-label="Network notice">
          <p className="announce-inner">
            <span className="live-dot" aria-hidden="true" />
            <span>
              {MAINNET_LIVE ? (
                <strong>Mainnet.</strong>
              ) : (
                <>
                  <strong>Public testnet.</strong> tSWNM has no value. The mainnet has not started.
                </>
              )}
            </span>
            <Link href={MAINNET_LIVE ? "/status" : "/testnet"}>{MAINNET_LIVE ? "Network status" : "Testnet details"}</Link>
          </p>
        </div>
        <header className="site-header">
          <div className="hdr">
            <Link href="/" className="brand" aria-label="Swanomaly, home">
              <Logo size="md" />
            </Link>
            <SiteNav main={main} more={more} cta={{ href: "/mine", label: "Start mining" }}>
              <ThemeSwitch />
            </SiteNav>
          </div>
        </header>
        <MainShell>
          {children}
        </MainShell>
        <footer className="site-footer">
          <div className="footer-grid">
            <div className="footer-brand">
              <Link href="/" className="brand" aria-label="Swanomaly, home">
                <Logo size="md" />
              </Link>
              <p>Mining that explores rare scenarios. Every attempt is a run of a scientific model, and anyone can run it again to check it.</p>
              {social.discord || social.x ? (
                <p className="footer-social">
                  {social.discord ? (
                    <a href={social.discord} rel="noopener noreferrer">
                      Discord
                    </a>
                  ) : null}
                  {social.x ? (
                    <a href={social.x} rel="noopener noreferrer">
                      X
                    </a>
                  ) : null}
                </p>
              ) : null}
            </div>
            {FOOTER.map((col) => (
              <nav key={col.title} aria-labelledby={`f-${col.title}`} className="footer-col">
                <h2 id={`f-${col.title}`}>{col.title}</h2>
                <ul role="list">
                  {col.links.map((l) => (
                    <li key={`${l.href}-${l.label}`}>
                      {l.external ? (
                        <a href={linkTarget(l.external)}>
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
          <div className="footer-base">
            <p>Simulation-based insight. Not a real-world forecast. Nothing here is investment advice.</p>
            <p>Swanomaly. Miners get their rewards and no right over any result; only the founder confirms a discovery.</p>
          </div>
        </footer>
      </body>
    </html>
  );
}
