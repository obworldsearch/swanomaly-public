// What each mainnet launch table's small model learns from, and the reserves that go with the three tasks that borrow a host table.
// Public wording of ADR 0146, 0149, 0154, 0155, 0157 and 0166 (the same lines as the public site). Only tables of the mainnet launch set
// are listed: any other table (the testnet has its own twelve) has no entry here and the pages say nothing about its data.
// A training-only entry (never mined) is shown only when the chain's API reports its model, so the pages fit a chain with or without it.

export interface TableLearns {
  code: string;
  id: number;
  /** A training task that belongs to no mined table. */
  trainingOnly?: boolean;
  /** One line, plain words: what the model predicts and from what. */
  learns: string;
  /** The credit line of its data, with the non-endorsement the source asks for. */
  credit: string;
}

export const LAUNCH_LEARNS: readonly TableLearns[] = [
  {
    code: "ATM-03",
    id: 1003,
    learns: "Whether a station records at least 25.4 mm of rain the next day, from public daily precipitation records.",
    credit: "Public daily precipitation records (NOAA GHCN-Daily). NOAA does not endorse this table.",
  },
  {
    code: "ATM-04",
    id: 1004,
    learns: "Whether the wind of a tropical cyclone rises sharply within 24 hours, from public hurricane records.",
    credit: "Public hurricane records (NOAA National Hurricane Center, HURDAT2). NOAA does not endorse this table.",
  },
  {
    code: "SWX-01",
    id: 9001,
    learns: "Whether the Kp geomagnetic index reaches 5 within 24 hours, from public records of the solar wind and of the Kp index.",
    credit: "Public records of the solar wind (NASA OMNI2) and of the Kp index (GFZ Potsdam, CC BY 4.0). Neither NASA nor GFZ endorses this table.",
  },
  {
    code: "SWX-04",
    id: 9004,
    learns: "A vetting task on public Kepler candidates, not the physics of this table: it predicts the catalogue's confirmed or false-positive disposition for stars held out at random.",
    credit:
      "Catalogue of Kepler candidates of Lissauer et al. 2024 (Planetary Science Journal 5, 152, arXiv 2311.00238), CC BY 4.0, modified: ten columns selected and transformed. The authors do not endorse this table or this work.",
  },
  {
    code: "SPA-06",
    id: 8006,
    learns: "A vetting task on public TESS candidates, not the physics of this table: it predicts the catalogue's planet or false-positive disposition for candidates found after those it trained on.",
    credit:
      "TESS Objects of Interest catalogue of Guerrero et al. 2021 (arXiv 2103.12538), CC BY 4.0, and our measurements on TESS light curves from the Mikulski Archive for Space Telescopes (MAST), modified. Neither the authors nor MAST endorse this table or this work.",
  },
  {
    code: "FIN-01",
    id: 15001,
    learns: "Whether a euro foreign-currency reference rate moves by 1 % or more the next day, from public reference rates.",
    credit:
      "Source: European Central Bank (ECB), euro foreign exchange reference rates. The records are modified: the daily changes and the 1 % label are computed from the rates. The ECB does not endorse this table or this work.",
  },
  {
    code: "PHY-12",
    id: 23012,
    learns:
      "A modest correlation between how pairs of muons look (isolation, track offsets, transverse momentum) and whether their mass lies in the J/psi window, on public CMS open data of 2012.",
    credit: "CMS open data of 2012 (CERN Open Data portal, CC0). CERN and the CMS experiment do not endorse this table or this work.",
  },
  {
    code: "SPA-10",
    id: 8010,
    trainingOnly: true,
    learns: "Training only, never mined: whether a signal already found in a TESS light curve was later recorded as planet-like or as a false positive. It searches nothing and confirms nothing.",
    credit:
      "TESS light curves from the Mikulski Archive for Space Telescopes (MAST) and labels of the TESS Objects of Interest catalogue of Guerrero et al. 2021 (arXiv 2103.12538), CC BY 4.0, modified. Neither the authors nor MAST endorse this table or this work.",
  },
];

/** The entries of a chain: the mined tables, and each training-only task whose code the chain reports. */
export function launchLearns(trainingOnly: readonly string[]): TableLearns[] {
  return LAUNCH_LEARNS.filter((t) => !t.trainingOnly || trainingOnly.includes(t.code));
}

const WORDS = ["zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve"];
const word = (n: number) => WORDS[n] ?? String(n);

/** The opening sentence about the models, with its counts taken from the entries listed. */
export function launchIntro(listed: readonly TableLearns[]): string {
  const only = listed.filter((t) => t.trainingOnly).length;
  const which = only === 0 ? "" : ` (${word(listed.length - only)} mined tables and ${word(only)} training-only task${only === 1 ? "" : "s"})`;
  return `On the mainnet the ${word(listed.length)} models${which} do not learn from simulations: each one learns a small question from a public file of real records, fixed at the genesis.`;
}

export function learnsOf(code: string): TableLearns | undefined {
  return LAUNCH_LEARNS.find((t) => t.code === code);
}

/** A real-data task that borrows a host table: its verdict is valid at the host table's id only. */
export interface BorrowedTask {
  code: string;
  id: number;
  /** Short name of the task. */
  name: string;
  /** What it is asked to predict, in plain words. */
  predicts: string;
  /** What it is not. */
  notThis: string;
  reserves: readonly string[];
}

export const BORROWED_TASKS: readonly BorrowedTask[] = [
  {
    code: "SWX-04",
    id: 9004,
    name: "Kepler candidate vetting",
    predicts:
      "From ten properties of a candidate transit signal and the brightness of its star, whether the catalogue records it as a planet or as a false positive.",
    notThis: "It is not the physics of this table. It finds no planet and claims none.",
    reserves: [
      "It is graded on stars held out at random, not on a later decision: it says nothing about the future.",
      "Part of the catalogue's label comes from software and from statistical validation that use the same kinds of properties as the inputs, so part of what the model learns may be those rules.",
      "A reading is valid only at the id of the table that hosts the task (9004).",
    ],
  },
  {
    code: "SPA-06",
    id: 8006,
    name: "TESS candidate vetting",
    predicts:
      "Whether the catalogue records a TESS candidate as a planet or as a false positive, graded on candidates found after the ones the model trained on.",
    notThis: "It is not the physics of superflares. It finds no planet and claims none.",
    reserves: [
      "Part of the catalogue's label comes from software vetting, so part of what the model learns may be those rules.",
      "It is graded on candidates found after the ones it trained on: a retrospective reading of one catalogue, not a test on future candidates.",
      "A reading is valid only at the id of the table that hosts the task (8006).",
    ],
  },
  {
    code: "PHY-12",
    id: 23012,
    name: "CMS dimuon mass window",
    predicts:
      "From the momentum of each muon, how isolated it is and how far its track starts from the collision point, whether the pair's mass lies in the 3.0 to 3.2 GeV window.",
    notThis: "It is a modest correlation on real records. It is not a physics result.",
    reserves: [
      "The graded records come from a later data-taking period than the training ones, but from the same year and the same trigger.",
      "The sample is shaped by the 2012 trigger.",
      "Which inputs carry the effect is not known: no ablation was run.",
      "A reading is valid only at the id of the table that hosts the task (23012).",
    ],
  },
];

export function borrowedOf(code: string): BorrowedTask | undefined {
  return BORROWED_TASKS.find((t) => t.code === code);
}

/** The reserves every model shares, whatever its task. */
export const SHARED_RESERVES: readonly string[] = [
  "The score is a measurement on records or runs the model never trained on. It is graded against a constant guess that ignores the inputs, nothing else.",
  "A window holds a limited number of graded runs (shown beside every score), so one window is a noisy reading: look at the windows together.",
  "The models are small and the files are finite: a model can fit its training records better than it predicts new ones, which only the held-out score shows.",
  "The score never changes which blocks are accepted or what is paid, and it confirms nothing.",
];
