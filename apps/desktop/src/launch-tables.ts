// The launch tables of the mainnet that are in the draw (equal weight: each block draws one of them) and the ones that left it, with what each model learns and the credit
// its data carries, and the training tasks that belong to no mined table. The ids and codes are the chain's; the wording follows the launch tables of the public site (apps/web/lib/site.ts).
// Nothing here is a live figure: the live figures come from the API (see ai-view.ts).
import { FAMILIES, type Family } from "@swanomaly/ui";

/** What kind of real-data task a table may also carry: an event the next day, a vetting of candidates, or a correlation in particle data. */
export type TaskKind = "event" | "vetting" | "correlation";

export interface LaunchTable {
  id: number;
  code: string;
  /** Public name of the table. */
  name: string;
  /** What the table's small model learns from, in plain words. */
  learns: string;
  task: TaskKind;
  /** Where the real data comes from, short. */
  source: string;
  /** The credit line, with the non-endorsement. */
  credit: string;
  /** Reserves to repeat wherever the real-data task is described (Kepler task). */
  reserve?: string;
}

export const LAUNCH_TABLES: readonly LaunchTable[] = [
  {
    id: 1004,
    code: "ATM-04",
    name: "Tropical cyclone intensity",
    learns: "whether the wind of a cyclone rises sharply within 24 hours, from public hurricane records",
    task: "event",
    source: "NOAA HURDAT2",
    credit: "NOAA National Hurricane Center hurricane records (HURDAT2). NOAA does not endorse this table.",
  },
  {
    id: 9001,
    code: "SWX-01",
    name: "Geomagnetic superstorm",
    learns: "whether the Kp geomagnetic index reaches 5 within 24 hours, from public records of the solar wind and of the Kp index",
    task: "event",
    source: "NASA OMNI2 and GFZ Kp",
    credit: "NASA OMNI2 solar-wind records and the GFZ Potsdam Kp index (CC BY 4.0). Neither NASA nor GFZ endorses this table.",
  },
  {
    id: 9004,
    code: "SWX-04",
    name: "Ionospheric blackout",
    learns: "a vetting task on public Kepler candidates: it predicts the catalogue's confirmed or false-positive disposition for stars held out at random",
    task: "vetting",
    source: "Lissauer et al. 2024, Kepler",
    credit: "Catalogue of Kepler candidates of Lissauer et al. 2024 (Planetary Science Journal 5, 152, arXiv 2311.00238), CC BY 4.0, modified: ten columns selected and transformed. The authors do not endorse this table.",
    reserve:
      "A measurement on stars held out at random, not a forecast. The catalogue's labels are partly produced by software, so part of what the model learns is the same kind of rule that software applies.",
  },
  {
    id: 8006,
    code: "SPA-06",
    name: "Superflare",
    learns: "a vetting task on public TESS candidates: it predicts the catalogue's planet or false-positive disposition for candidates found after those it trained on",
    task: "vetting",
    source: "Guerrero et al. 2021 and MAST, TESS",
    credit: "TESS Objects of Interest catalogue of Guerrero et al. 2021 (arXiv 2103.12538), CC BY 4.0, and our measurements on TESS light curves from the Mikulski Archive for Space Telescopes (MAST), modified. Neither the authors nor MAST endorse this table.",
  },
  {
    id: 15001,
    code: "FIN-01",
    name: "Market crash",
    learns: "whether a euro foreign-currency reference rate moves by 1 % or more the next day, from public reference rates",
    task: "event",
    source: "ECB reference rates",
    credit: "European Central Bank euro foreign exchange reference rates, modified. The ECB does not endorse this table.",
  },
  {
    id: 23012,
    code: "PHY-12",
    name: "Dimuon bump search",
    learns: "a modest correlation between how pairs of muons look (isolation, track offsets, transverse momentum) and whether their mass lies in the J/psi window, on public CMS open data of 2012",
    task: "correlation",
    source: "CMS open data 2012",
    credit: "CMS open data of 2012 (CERN Open Data portal, CC0). CERN and the CMS experiment do not endorse this table.",
  },
];

/** Launch tables that left the draw: no block is mined on them any more. Blocks won on them before keep their name and their credit. */
export const RETIRED_TABLES: readonly LaunchTable[] = [
  {
    id: 1003,
    code: "ATM-03",
    name: "Extreme rainfall",
    learns: "whether a station records at least 25.4 mm of rain the next day, from public daily precipitation records",
    task: "event",
    source: "NOAA GHCN-Daily",
    credit: "NOAA GHCN-Daily daily precipitation records. NOAA does not endorse this table.",
  },
];

export const LAUNCH_TABLE_IDS: readonly number[] = LAUNCH_TABLES.map((t) => t.id);

/**
 * The training tasks of draw weight 0: never drawn, so never mined; every full node takes their training step with every block. The app
 * shows one only when the chain's API reports its model.
 */
export const TRAINING_ONLY_TASKS: readonly LaunchTable[] = [
  {
    id: 8010,
    code: "SPA-10",
    name: "TESS light-curve vetting",
    learns: "whether a signal already found in a TESS light curve was later recorded as planet-like or as a false positive, from values measured on the light curve itself",
    task: "vetting",
    source: "MAST and Guerrero et al. 2021, TESS",
    credit: "TESS light curves from the Mikulski Archive for Space Telescopes (MAST) and labels of the TESS Objects of Interest catalogue of Guerrero et al. 2021 (arXiv 2103.12538), CC BY 4.0, modified. Neither the authors nor MAST endorse this table.",
  },
];

export function trainingTask(id: number): LaunchTable | null {
  return TRAINING_ONLY_TASKS.find((t) => t.id === id) ?? null;
}

const WORDS = ["zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve"];

/** A small count written out, for a sentence: 7 is "seven". */
export function countWord(n: number): string {
  return WORDS[n] ?? String(n);
}

/** "six": how many tables are mined on the mainnet. */
export const MINED_COUNT = countWord(LAUNCH_TABLES.length);

export function launchTable(id: number | null | undefined): LaunchTable | null {
  return id === null || id === undefined ? null : (LAUNCH_TABLES.find((t) => t.id === id) ?? RETIRED_TABLES.find((t) => t.id === id) ?? null);
}

/** The family of a launch table (colour and name), from the table id. */
export function launchFamily(id: number): Family | null {
  return FAMILIES[Math.floor(id / 1000) - 1] ?? null;
}

export const TASK_LABEL: Record<TaskKind, string> = {
  event: "Event task",
  vetting: "Vetting task",
  correlation: "Correlation task",
};

/** How a table is called in a sentence: "Extreme rainfall (ATM-03)"; a table that is not a launch table keeps its family name or id. */
export function tableLabel(id: number, fallbackName?: string): string {
  const t = launchTable(id);
  if (t) return `${t.name} (${t.code})`;
  return fallbackName ?? `Table ${id}`;
}
