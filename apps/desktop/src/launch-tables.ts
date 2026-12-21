// The seven launch tables of the mainnet (equal weight: each is drawn one block in seven), with what each model learns and the credit
// its data carries. The ids and codes are the chain's; the wording follows the launch tables of the public site (apps/web/lib/site.ts).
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
    id: 1003,
    code: "ATM-03",
    name: "Extreme rainfall",
    learns: "whether a station records at least 25.4 mm of rain the next day, from public daily precipitation records",
    task: "event",
    source: "NOAA GHCN-Daily",
    credit: "NOAA GHCN-Daily daily precipitation records. NOAA does not endorse this table.",
  },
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
    learns: "a vetting task on public Kepler candidates: it predicts the archive's confirmed or false-positive disposition for stars held out at random",
    task: "vetting",
    source: "NASA Exoplanet Archive, Kepler",
    credit: "NASA Exoplanet Archive, Kepler Objects of Interest. NASA and the archive do not endorse this table.",
    reserve:
      "A measurement on stars held out at random, not a forecast. The archive's labels are partly produced by software, so part of what the model learns is the same kind of rule that software applies.",
  },
  {
    id: 8006,
    code: "SPA-06",
    name: "Superflare",
    learns: "a vetting task on public TESS candidates: it predicts the archive's planet or false-positive disposition for candidates found after those it trained on",
    task: "vetting",
    source: "NASA Exoplanet Archive, TESS",
    credit: "NASA Exoplanet Archive, TESS Objects of Interest. NASA and the archive do not endorse this table.",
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

export const LAUNCH_TABLE_IDS: readonly number[] = LAUNCH_TABLES.map((t) => t.id);

export function launchTable(id: number | null | undefined): LaunchTable | null {
  return id === null || id === undefined ? null : (LAUNCH_TABLES.find((t) => t.id === id) ?? null);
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
