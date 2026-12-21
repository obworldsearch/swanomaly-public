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

/** The public source repository (Apache-2.0): the node, the miner, the table simulators and the applications. */
export const SOURCE_URL = "https://github.com/obworldsearch/swanomaly-public";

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

/** Where a link to another place of the project points. */
export function linkTarget(kind: "explorer" | "wallet" | "api" | "source"): string {
  return kind === "source" ? SOURCE_URL : companion(kind);
}

export interface NavLink {
  href: string;
  label: string;
  /** A link to another app of the project (opens in the same tab, marked with an arrow). */
  external?: "explorer" | "wallet" | "api" | "source";
}

/** The header's main links, in reading order: what it is, try it, build on it. */
export const NAV_MAIN: readonly NavLink[] = [
  { href: "/how-it-works", label: "How it works" },
  { href: "/ai", label: "AI" },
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
      { href: "/ai", label: "The AI trained by miners" },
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
      { href: "/source", label: "Source code", external: "source" },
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
  "/ai",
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

/** The kind of real-data task a launch table carries. */
export type TaskKind = "event" | "vetting" | "correlation";

export interface LaunchTable {
  code: string;
  id: number;
  name: string;
  /** The table has an NVIDIA CUDA engine in its sources (ADR 0122); the signed packages published so far carry the processor engine only. */
  cuda: boolean;
  /** What the table's small model learns from, in plain words (mainnet launch tables only). */
  learns?: string;
  /** What the table simulates and searches, in plain words (section 1 of its signed design document). */
  simulates?: string;
  /** The kind of real-data task: an event the next day, a vetting of candidates, or a correlation in particle data. */
  task?: TaskKind;
  /** Where the data comes from, short. The full credits are in DATA_CREDITS. */
  source?: string;
  /** The short credit and non-endorsement line shown on the table's card. */
  credit?: string;
}

/**
 * The seven launch tables of the mainnet (ADR 0157, with SWX-04 added by ADR 0166): equal base weight, so each is drawn one block in seven.
 * The registry on the API is the source of truth; this list is the page's fallback and its explanation. Each table trains a small model on a
 * real public data file (`learns`): a modest pattern scored on held-out records, never a discovery.
 */
export const LAUNCH_TABLES: readonly LaunchTable[] = [
  {
    code: "ATM-03",
    id: 1003,
    name: "Extreme rainfall",
    cuda: true,
    learns: "whether a station records at least 25.4 mm of rain the next day, from public daily precipitation records",
    simulates: "A space and time model of rainstorms whose cells grow stronger with temperature, searched for the rarest 24-hour downpours at catchment scale.",
    task: "event",
    source: "NOAA GHCN-Daily",
    credit: "NOAA GHCN-Daily daily precipitation records. NOAA does not endorse this table.",
  },
  {
    code: "ATM-04",
    id: 1004,
    name: "Tropical cyclone intensity",
    cuda: true,
    learns: "whether the wind of a cyclone rises sharply within 24 hours, from public hurricane records",
    simulates: "A reduced model of cyclone intensity run through a random environment, searched for the strongest winds and the fastest intensification.",
    task: "event",
    source: "NOAA HURDAT2",
    credit: "NOAA National Hurricane Center hurricane records (HURDAT2). NOAA does not endorse this table.",
  },
  {
    code: "SWX-01",
    id: 9001,
    name: "Geomagnetic superstorm",
    cuda: true,
    learns: "whether the Kp geomagnetic index reaches 5 within 24 hours, from public records of the solar wind and of the Kp index",
    simulates: "The solar wind pushing on the Earth's magnetic field, with random coronal mass ejections, searched for the deepest geomagnetic storm.",
    task: "event",
    source: "NASA OMNI2 and GFZ Kp",
    credit: "NASA OMNI2 solar-wind records and the GFZ Potsdam Kp index (CC BY 4.0). Neither NASA nor GFZ endorses this table.",
  },
  {
    code: "SWX-04",
    id: 9004,
    name: "Ionospheric blackout",
    cuda: true,
    learns: "a vetting task on public Kepler candidates: it predicts the archive's confirmed or false-positive disposition for stars held out at random",
    simulates: "Solar flares that black out high-frequency radio on the sunlit Earth, searched for the largest cumulative blackout over about one solar rotation.",
    task: "vetting",
    source: "NASA Exoplanet Archive, Kepler",
    credit: "NASA Exoplanet Archive, Kepler Objects of Interest. NASA and the archive do not endorse this table.",
  },
  {
    code: "SPA-06",
    id: 8006,
    name: "Superflare",
    cuda: true,
    learns: "a vetting task on public TESS candidates: it predicts the archive's planet or false-positive disposition for candidates found after those it trained on",
    simulates: "A random build-up and release of energy in a star, searched for the largest superflare of a fixed period.",
    task: "vetting",
    source: "NASA Exoplanet Archive, TESS",
    credit: "NASA Exoplanet Archive, TESS Objects of Interest. NASA and the archive do not endorse this table.",
  },
  {
    code: "FIN-01",
    id: 15001,
    name: "Market crash",
    cuda: true,
    learns: "whether a euro foreign-currency reference rate moves by 1 % or more the next day, from public reference rates",
    simulates: "A market model whose daily moves sometimes jump far beyond the usual, searched for the worst one-day fall.",
    task: "event",
    source: "ECB reference rates",
    credit: "European Central Bank euro foreign exchange reference rates, modified. The ECB does not endorse this table.",
  },
  {
    code: "PHY-12",
    id: 23012,
    name: "Dimuon bump search",
    cuda: true,
    learns: "a modest correlation between how pairs of muons look (isolation, track offsets, transverse momentum) and whether their mass lies in the J/psi window, on public CMS open data of 2012",
    simulates: "Simulated counts of muon pairs by mass, with random counting noise, scanned for the largest excess over the smooth background.",
    task: "correlation",
    source: "CMS open data 2012",
    credit: "CMS open data of 2012 (CERN Open Data portal, CC0). CERN and the CMS experiment do not endorse this table.",
  },
];

/** The tables the running public testnet draws from: its own set of twelve (ADR 0135), not the mainnet's. */
export const TESTNET_TABLES: readonly LaunchTable[] = [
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

/** The credits and non-endorsement lines that go with the data the seven models learn from (public wording of ADR 0149, 0154, 0155 and 0166). */
export const DATA_CREDITS: readonly string[] = [
  "Trained on public daily precipitation records (NOAA GHCN-Daily) and on public hurricane records (NOAA National Hurricane Center, HURDAT2). NOAA does not endorse these tables.",
  "Trained on public records of the solar wind (NASA OMNI2) and of the Kp index (GFZ Potsdam, CC BY 4.0).",
  "Source: European Central Bank (ECB), euro foreign exchange reference rates. The records are modified: the daily changes and the 1 % label are computed from the rates. The ECB does not endorse this table or this work.",
  "This research has made use of the NASA Exoplanet Archive, which is operated by the California Institute of Technology, under contract with the National Aeronautics and Space Administration under the Exoplanet Exploration Program. The Kepler task uses the archive's cumulative table of Kepler Objects of Interest (DOI 10.26133/NEA4); the TESS task uses its table of TESS Objects of Interest (the archive lists no DOI for that table). The archive asks to be cited as Christiansen et al. (2025), Planetary Science Journal, DOI 10.3847/PSJ/ade3c2. NASA and the archive do not endorse these tables or this work.",
  "Trained on CMS open data of 2012 (CERN Open Data portal, CC0). CERN and the CMS experiment do not endorse this table or this work.",
];

/**
 * THE MAINNET FACTS a visitor needs, in one place (wallet, download, docs, token and AI pages read them here). A test keeps each equal to the
 * chain's own constant. Nothing here is a date or a promise.
 */
export const MAINNET = {
  name: "Mainnet",
  coin: "SWNM",
  addressPrefix: "swnm1",
  /** SLIP-0044 coin type of every mainnet wallet (ADR 0159). */
  coinType: 1_000_000,
  /** Both signatures are required on a hybrid address (ADR 0134 and 0144). */
  signatures: "Ed25519 and ML-DSA-65",
  /** Blocks in one scoring window of the AI models, and in one day (crates/swanomaly-primitives, TRAIN_WINDOW_BLOCKS). */
  windowBlocks: 720,
  /** The relief that lets a chain that lost most of its hash rate restart sooner: one bit of difficulty per 300 s of waiting after the grace (ADR 0165). */
  stallReliefSeconds: 300,
} as const;

/**
 * The address the Development Fund pays, fixed in the genesis for the life of the chain (ADR 0164). It stays null until the founder's launch
 * genesis is built with it: the pages that print it show the design without the address until then. Set it to the address written in the genesis.
 */
export const FUND_PAYOUT_ADDRESS: string | null = null;

/**
 * True on the day the mainnet is running and the site's API answers with it. One switch for the few sentences that differ before and after
 * (the notice bar, the wallet's address row). The founder or the release manager sets it with the release that goes live; it is never a date.
 */
export const MAINNET_LIVE = false;
