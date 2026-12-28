// What the pages say about each simulation of the mainnet, in one place: its short name, what it searches and which
// illustration goes with it. Names and descriptions follow the table registry; the draw itself is always read from the chain.
import type { SimKind } from "./engine.ts";

export interface SimInfo {
  id: number;
  code: string;
  /** Name in the registry, in plain words. */
  name: string;
  /** One or two words, for chips and labels. */
  short: string;
  group: "earth" | "space" | "economy" | "science";
  /** Family sigil (brand/sigils). */
  sigil: "atm" | "spa" | "swx" | "fin" | "phy" | "";
  /** Which animated illustration goes with it; null for none. */
  kind: SimKind | null;
  /** What the simulation is and what it searches. */
  about: string;
  /** The question its AI model learns to answer. */
  question: string;
}

export const SIMS: readonly SimInfo[] = [
  {
    id: 1004,
    code: "ATM-04",
    name: "Tropical cyclone intensity",
    short: "Cyclone",
    group: "earth",
    sigil: "atm",
    kind: 0,
    about: "A reduced model of cyclone intensity run through a random environment, searched for the strongest winds and the fastest intensification.",
    question: "Will a cyclone's wind rise sharply within 24 hours?",
  },
  {
    id: 8006,
    code: "SPA-06",
    name: "Superflare",
    short: "Superflare",
    group: "space",
    sigil: "spa",
    kind: 1,
    about: "A random build-up and release of energy in a star, searched for the largest superflare of a fixed period.",
    question: "Is this TESS candidate listed as a planet or a false positive?",
  },
  {
    id: 9001,
    code: "SWX-01",
    name: "Geomagnetic superstorm",
    short: "Superstorm",
    group: "space",
    sigil: "swx",
    kind: 2,
    about: "The solar wind pushing on the Earth's magnetic field, with random coronal mass ejections, searched for the deepest geomagnetic storm.",
    question: "Will the Kp index reach 5 within 24 hours?",
  },
  {
    id: 9004,
    code: "SWX-04",
    name: "Ionospheric blackout",
    short: "Radio blackout",
    group: "space",
    sigil: "swx",
    kind: 3,
    about: "Solar flares that black out high-frequency radio on the sunlit Earth, searched for the largest cumulative blackout over about one solar rotation.",
    question: "Is this Kepler candidate listed as a planet or a false positive?",
  },
  {
    id: 15001,
    code: "FIN-01",
    name: "Market crash",
    short: "Market crash",
    group: "economy",
    sigil: "fin",
    kind: 4,
    about: "A market model whose daily moves sometimes jump far beyond the usual, searched for the worst one-day fall.",
    question: "Will a euro exchange rate move by 1 % or more tomorrow?",
  },
  {
    id: 23012,
    code: "PHY-12",
    name: "Dimuon bump search",
    short: "Particle bump",
    group: "science",
    sigil: "phy",
    kind: 5,
    about: "Simulated counts of muon pairs by mass, with random counting noise, scanned for the largest excess over the smooth background.",
    question: "Does this pair of muons fall in the J/psi mass window?",
  },
  {
    id: 1003,
    code: "ATM-03",
    name: "Extreme rainfall",
    short: "Extreme rain",
    group: "earth",
    sigil: "atm",
    kind: 6,
    about: "A space and time model of rainstorms whose cells grow stronger with temperature, searched for the rarest 24-hour downpours at catchment scale.",
    question: "Will this station record 25.4 mm of rain or more tomorrow?",
  },
  {
    id: 8010,
    code: "SPA-10",
    name: "TESS light-curve vetting",
    short: "Light curves",
    group: "space",
    sigil: "spa",
    kind: null,
    about: "Training only, never mined: its model learns from real light curves and no miner works on it.",
    question: "Was this light-curve signal later listed as planet-like?",
  },
];

const BY_ID = new Map(SIMS.map((s) => [s.id, s] as const));
const BY_CODE = new Map(SIMS.map((s) => [s.code, s] as const));

/** Block 0 carries no simulation. */
export const GENESIS: SimInfo = { id: 0, code: "Genesis", name: "No simulation", short: "Genesis", group: "science", sigil: "", kind: null, about: "", question: "" };

/** A table this page knows, or a plain entry made from what the registry says of it (another chain, a later table). */
export function simOf(id: number, registry?: { code: string; name: string } | null): SimInfo {
  if (id === 0) return GENESIS;
  const known = BY_ID.get(id);
  if (known && (!registry || registry.code === known.code)) return known;
  const code = registry?.code ?? `#${id}`;
  const family = code.slice(0, 3).toLowerCase();
  const group = ["atm", "cli", "geo", "cry", "fir"].includes(family) ? "earth" : ["spa", "swx"].includes(family) ? "space" : family === "fin" ? "economy" : "science";
  return { id, code, name: registry?.name ?? `Table ${id}`, short: registry?.name ?? code, group, sigil: "", kind: null, about: "", question: "" };
}

export const simByCode = (code: string): SimInfo | undefined => BY_CODE.get(code.toUpperCase());
