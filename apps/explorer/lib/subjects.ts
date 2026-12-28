// The seven research subjects in plain words, with where each one stands. Written by hand from the reports of the studies: a change of
// status there must be written here too.
import type { SimKind } from "@swanomaly/ui/stage";

export interface Subject {
  code: string;
  name: string;
  /** What it looks for. */
  looks: string;
  /** What was found so far. */
  found: string;
  status: string;
  tone: "ok" | "no" | "";
  /** Its illustration: a simulation, or the sky of the star search. */
  sim: SimKind | null;
  group: "earth" | "space" | "economy" | "science";
}

export const SUBJECTS: readonly Subject[] = [
  { code: "spa06", name: "Exoplanets", looks: "Planets that dim their star as they pass in front of it.", found: "It finds known planets again, and no new one. Its control fails: flipped light gives nearly as many signals as real light.", status: "Finds the known", tone: "", sim: null, group: "space" },
  { code: "atm04", name: "Cyclones", looks: "Which cyclones will strengthen unusually fast.", found: "The AI beats simple methods on five basins. Trained on two basins only, it misses its criteria elsewhere.", status: "Model measured", tone: "ok", sim: 0, group: "earth" },
  { code: "swx01", name: "Geomagnetic storms", looks: "What the solar wind does to the Earth's magnetic field.", found: "For the next 3-hour Kp index, the AI beats the best method without AI. For the Dst index, the gain did not hold in 2026.", status: "Model measured", tone: "ok", sim: 2, group: "space" },
  { code: "swx04", name: "Ionosphere", looks: "The map of the upper atmosphere a few hours ahead.", found: "The forecast passes its controls, from 2 to 24 hours after the last map read.", status: "Model measured", tone: "ok", sim: 3, group: "space" },
  { code: "fin01", name: "Markets", looks: "Signs that come before a large move.", found: "A small gain on past data, clear on part of the tests only.", status: "Partial", tone: "", sim: 4, group: "economy" },
  { code: "atm03", name: "Extreme rainfall", looks: "Whether very heavy rain is becoming more frequent.", found: "Its global results are suspended: the source files hold impossible days.", status: "Suspended", tone: "no", sim: 6, group: "earth" },
  { code: "phy12", name: "Particles", looks: "An unexpected bump in collision data from CERN.", found: "No excess counts as a finding, and one of its own controls still fails.", status: "Not validated", tone: "no", sim: 5, group: "science" },
];
export const subjectOf = (code: string): Subject | undefined => SUBJECTS.find((s) => s.code === code);
export const subjectName = (code: string): string => subjectOf(code)?.name ?? code.toUpperCase();
