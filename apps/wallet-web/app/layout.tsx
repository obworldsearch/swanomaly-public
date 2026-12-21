// Web wallet shell (§17.2).
import type { Metadata, Viewport } from "next";
import { headers } from "next/headers";
import type { ReactNode } from "react";

import { THEME_SCRIPT } from "@swanomaly/ui";
import { Logo } from "@swanomaly/ui/react";

import interLatin from "../../../packages/ui/node_modules/@fontsource-variable/inter/files/inter-latin-wght-normal.woff2";
import groteskLatin from "../../../packages/ui/node_modules/@fontsource-variable/space-grotesk/files/space-grotesk-latin-wght-normal.woff2";
import { ThemeButton } from "../components/ThemeButton.tsx";
import { networkLabel } from "../lib/network.ts";
import "./globals.css";

export const metadata: Metadata = {
  title: "Swanomaly Wallet",
  description: "The Swanomaly web wallet: non-custodial, with hybrid quantum-resistant addresses. Keys and signing stay in this browser.",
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

export default async function RootLayout({ children }: { children: ReactNode }) {
  const nonce = (await headers()).get("x-nonce") ?? undefined;
  const network = process.env.SWANOMALY_NETWORK ?? "devnet";
  return (
    <html lang="en" data-theme="ink" suppressHydrationWarning>
      <head>
        <script nonce={nonce} dangerouslySetInnerHTML={{ __html: THEME_SCRIPT }} />
        {/* The two faces every screen paints first: fetched with the stylesheet, so the text is not redrawn (and the layout does not shift) when they arrive. */}
        <link rel="preload" as="font" type="font/woff2" href={fontUrl(groteskLatin)} crossOrigin="anonymous" />
        <link rel="preload" as="font" type="font/woff2" href={fontUrl(interLatin)} crossOrigin="anonymous" />
      </head>
      <body className="w-body">
        <a href="#main" className="w-skip">
          Skip to content
        </a>
        <header className="w-header">
          <div className="w-header__inner">
            <Logo label="Wallet" size="md" />
            <span className="w-net" data-network={network}>{networkLabel(network as "mainnet" | "testnet" | "devnet")}</span>
            <div className="w-header__end">
              <div id="w-account" />
              <div id="w-actions" />
              <ThemeButton />
            </div>
          </div>
        </header>
        <main id="main" className="w-page">
          {children}
        </main>
        <footer className="w-footer">
          <p>Non-custodial: keys never leave this browser. For everyday amounts; keep savings in the desktop or mobile wallet.</p>
        </footer>
      </body>
    </html>
  );
}
