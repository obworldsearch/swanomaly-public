// Site-wide data of the website: navigation, the other public apps' addresses, the network facts a
// visitor needs, and the launch tables. One place, so the header, the footer, the sitemap and the pages
// cannot drift apart. No server address appears here: hosts are names under the site's own domain.

export const SITE_NAME = "Swanomaly";

/** The public API origin (runtime variable, like lib/api.ts). */
function publicApiOrigin(): string {
  return process.env.SWANOMALY_PUBLIC_API ?? "http://127.0.0.1:38550";
}

/** The domain the deployment runs under, read from the public API origin (`https://api.<domain>`), or null on a local machine. */
export function siteDomain(): string | null {
  const m = /^https:\/\/api\.([a-z0-9.-]+)\/?$/i.exec(publicApiOrigin());
  return m?.[1] ?? null;
}

/** The website's own origin (sitemap, canonical links, security.txt). */
export function siteOrigin(): string {
  const explicit = process.env.SWANOMALY_SITE_URL;
  if (explicit) return explicit.replace(/\/$/, "");
  const domain = siteDomain();
  return domain ? `https://${domain}` : "http://localhost:3200";
}

/** The explorer, the web wallet and the API: explicit variables win, else the names under the same domain. */
export function companion(kind: "explorer" | "wallet" | "api"): string {
  const explicit = { explorer: process.env.SWANOMALY_EXPLORER_URL, wallet: process.env.SWANOMALY_WALLET_URL, api: process.env.SWANOMALY_PUBLIC_API }[kind];
  if (explicit) return explicit.replace(/\/$/, "");
  const domain = siteDomain();
  if (domain) return `https://${kind}.${domain}`;
  return { explorer: "http://localhost:3100", wallet: "http://localhost:3300", api: "http://127.0.0.1:38550" }[kind];
}

/**
 * Search engines may index the site only when the founder says so. To open it, change this one line to true
 * (then build a release and update), or set SWANOMALY_ALLOW_INDEX=1 on the server. robots.txt, the page meta tags
 * and the sitemap all follow it.
 */
export const SEARCH_ENGINES_OPEN = false;

export function indexingAllowed(): boolean {
  return SEARCH_ENGINES_OPEN || process.env.SWANOMALY_ALLOW_INDEX === "1";
}

/**
 * The 29 family codes (lower case), as in the /domains/<code> addresses. The proxy answers 404 for any other address
 * before the page streams (the loading screen would otherwise send a 200); a test keeps this list equal to FAMILIES.
 */
export const FAMILY_SLUGS: readonly string[] = "atm cli hyd oce cry geo fir spa swx ene inf trn tel cyb fin soc hea bio agr ind mat che phy mth ais ins log urb alf".split(" ");

/** True when the address names a page of the site that exists only as a family or a legal text. */
export function isMissingPage(pathname: string): boolean {
  const p = pathname.replace(/\/+$/, "");
  const [, first, second, ...rest] = p.split("/");
  if (first === "domains" && second !== undefined) return rest.length > 0 || !FAMILY_SLUGS.includes(second);
  if (first === "legal" && second !== undefined) return rest.length > 0 || !ALL_PATHS.includes(`/legal/${second}`);
  return false;
}

export interface NavLink {
  href: string;
  label: string;
  /** A link to another app of the project (opens in the same tab, marked with an arrow). */
  external?: "explorer" | "wallet" | "api";
}

/** The header's main links, in reading order: what it is, try it, build on it. */
export const NAV_MAIN: readonly NavLink[] = [
  { href: "/how-it-works", label: "How it works" },
  { href: "/testnet", label: "Testnet" },
  { href: "/mine", label: "Mine" },
  { href: "/wallet", label: "Wallet" },
  { href: "/explorer", label: "Explorer", external: "explorer" },
  { href: "/docs", label: "Docs" },
  { href: "/roadmap", label: "Roadmap" },
];

/** The header's "More" menu. */
export const NAV_MORE: readonly NavLink[] = [
  { href: "/token", label: "SWNM" },
  { href: "/domains", label: "Domains and tables" },
  { href: "/faq", label: "FAQ" },
  { href: "/status", label: "Network status" },
  { href: "/security", label: "Security" },
  { href: "/enterprise", label: "Enterprise" },
  { href: "/about", label: "About" },
  { href: "/contact", label: "Contact" },
];

export interface FooterColumn {
  title: string;
  links: readonly NavLink[];
}

export const FOOTER: readonly FooterColumn[] = [
  {
    title: "Project",
    links: [
      { href: "/how-it-works", label: "How it works" },
      { href: "/domains", label: "Domains and tables" },
      { href: "/token", label: "SWNM" },
      { href: "/roadmap", label: "Roadmap" },
      { href: "/enterprise", label: "Enterprise" },
      { href: "/about", label: "About" },
    ],
  },
  {
    title: "Network",
    links: [
      { href: "/testnet", label: "Public testnet" },
      { href: "/status", label: "Network status" },
      { href: "/explorer", label: "Explorer", external: "explorer" },
      { href: "/api", label: "Public API" },
      { href: "/security", label: "Security" },
    ],
  },
  {
    title: "Build",
    links: [
      { href: "/mine", label: "Mine" },
      { href: "/download", label: "Download" },
      { href: "/wallet", label: "Wallet" },
      { href: "/docs", label: "Documentation" },
      { href: "/whitepaper", label: "White paper" },
      { href: "/faq", label: "FAQ" },
    ],
  },
  {
    title: "Legal",
    links: [
      { href: "/legal/terms", label: "Terms of use" },
      { href: "/legal/privacy", label: "Privacy" },
      { href: "/legal/cookies", label: "Cookies" },
      { href: "/legal/risk", label: "Risk disclosure" },
      { href: "/legal/safety", label: "Safety policy" },
      { href: "/legal/notice", label: "Legal notice" },
      { href: "/legal/testnet", label: "Testnet rules" },
      { href: "/legal/miner-licence", label: "Miner licence" },
      { href: "/contact", label: "Contact" },
    ],
  },
];

/** Every page of the site, for the sitemap and the dead-link test. */
export const ALL_PATHS: readonly string[] = [
  "/",
  "/how-it-works",
  "/testnet",
  "/mine",
  "/wallet",
  "/download",
  "/docs",
  "/whitepaper",
  "/api",
  "/status",
  "/roadmap",
  "/faq",
  "/token",
  "/domains",
  "/enterprise",
  "/about",
  "/security",
  "/contact",
  "/legal",
  "/legal/terms",
  "/legal/privacy",
  "/legal/cookies",
  "/legal/risk",
  "/legal/safety",
  "/legal/notice",
  "/legal/testnet",
  "/legal/miner-licence",
  "/legal/third-party",
];

/**
 * THE NETWORK FACTS OF THE PUBLIC TESTNET: the one place every page reads them from (testnet, mine, wallet, download, docs, API).
 * At a testnet reset, update this block and RELEASE_PUBLIC_KEY / RELEASE_KEY_ID in lib/release.ts; nothing else on the site holds
 * a network value. A test keeps chainId and addressPrefix equal to the chain's own constants (crates/swanomaly-primitives).
 */
export const NETWORK = {
  name: "Public testnet",
  chainId: 2,
  addressPrefix: "tswnm1",
  coin: "tSWNM",
  targetBlockSeconds: 120,
  /** Entry points, as host names under the site's domain. */
  nodeHost: "node-us-central",
  packagesPath: "/packages",
  /** Public key (hex) the table packages are signed with: the miner checks every package against it. */
  packageKey: "26d5646af248c59231e3d1645289897bd78a7d75862bdbc88855bcb02fd84bf1",
  /** The domain shown in examples when the site runs without a public API (a local machine). */
  exampleDomain: "swanomaly.org",
} as const;

/** The entry points of the network as full addresses, for the pages that print them. */
export function endpoints() {
  const domain = siteDomain() ?? NETWORK.exampleDomain;
  return {
    domain,
    node: `https://${NETWORK.nodeHost}.${domain}`,
    packages: `https://${domain}${NETWORK.packagesPath}`,
    api: companion("api"),
    explorer: companion("explorer"),
    wallet: companion("wallet"),
  };
}

/** The miner command with the network's entry points, as printed on the mining and testnet pages. */
export function minerCommand(opts: { gpu?: boolean } = {}): string {
  const e = endpoints();
  const lines = [
    "swanomaly-miner \\",
    `  --node ${e.node} \\`,
    `  --package-source ${e.packages} \\`,
    `  --release-key ${NETWORK.packageKey} \\`,
    `  --payout <your ${NETWORK.addressPrefix} address>${opts.gpu ? " \\" : ""}`,
  ];
  if (opts.gpu) lines.push("  --gpu");
  return lines.join("\n");
}

export interface LaunchTable {
  code: string;
  id: number;
  name: string;
  /** An NVIDIA CUDA engine ships in the testnet packages (ADR 0122). */
  cuda: boolean;
}

/** The twelve launch tables (ADR 0135). The registry on the API is the source of truth; this list is the page's fallback and its explanation. */
export const LAUNCH_TABLES: readonly LaunchTable[] = [
  { code: "ATM-11", id: 1011, name: "Lorenz-96 extremes (reference)", cuda: false },
  { code: "ATM-03", id: 1003, name: "Extreme rainfall", cuda: false },
  { code: "ATM-04", id: 1004, name: "Tropical cyclone intensity", cuda: true },
  { code: "OCE-01", id: 4001, name: "Rogue waves", cuda: true },
  { code: "SWX-01", id: 9001, name: "Geomagnetic superstorm", cuda: true },
  { code: "GEO-08", id: 6008, name: "Induced seismicity", cuda: true },
  { code: "ENE-01", id: 10001, name: "Cascading blackout", cuda: true },
  { code: "CYB-01", id: 14001, name: "Malware epidemic (abstract model)", cuda: true },
  { code: "SPA-02", id: 8002, name: "Debris cascade", cuda: true },
  { code: "MTH-02", id: 24002, name: "Cap sets", cuda: true },
  { code: "FIN-01", id: 15001, name: "Market crash", cuda: true },
  { code: "PHY-12", id: 23012, name: "Dimuon bump search", cuda: true },
];
