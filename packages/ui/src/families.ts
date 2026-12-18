// The 29 domain families in protocol order (ordinal = table id / 1000), with their public names
// and groups. Checked against crates/swanomaly-primitives/src/family.rs by the tests.
import { FAMILIES as SEAL_FAMILIES, type Group } from "@swanomaly/seal";

export const FAMILY_NAMES: Readonly<Record<string, string>> = {
  ATM: "Atmosphere and weather",
  CLI: "Climate system and tipping points",
  HYD: "Hydrology and water",
  OCE: "Ocean and coasts",
  CRY: "Cryosphere",
  GEO: "Solid Earth and geohazards",
  FIR: "Wildfire",
  SPA: "Space and astronomy",
  SWX: "Space weather",
  ENE: "Energy systems",
  INF: "Infrastructure and structures",
  TRN: "Transport and mobility",
  TEL: "Telecom and internet (synthetic networks)",
  CYB: "Cyber resilience (abstract models only)",
  FIN: "Finance and economy",
  SOC: "Society, crowds and services",
  HEA: "Public health (spread and capacity only)",
  BIO: "Life sciences and ecology",
  AGR: "Agriculture and food",
  IND: "Industrial and process safety (generic designs)",
  MAT: "Materials and batteries",
  CHE: "Chemistry (benign systems only)",
  PHY: "Physics and complex systems",
  MTH: "Mathematics and records",
  AIS: "AI and autonomous-system safety",
  INS: "Insurance (synthetic portfolios)",
  LOG: "Logistics and supply chains",
  URB: "Urban systems",
  ALF: "Artificial life and emergence (novelty-first)",
};

export const GROUP_NAMES: Readonly<Record<Group, string>> = {
  earth: "Earth and climate",
  water: "Water and ocean",
  space: "Space",
  infrastructure: "Infrastructure and mobility",
  energy: "Energy and industry",
  economy: "Economy and society",
  life: "Life and health",
  science: "Science and emergence",
};

export interface Family {
  ordinal: number;
  code: string;
  name: string;
  group: Group;
}

export const FAMILIES: readonly Family[] = SEAL_FAMILIES.map(([code, group], i) => ({
  ordinal: i + 1,
  code,
  name: FAMILY_NAMES[code] ?? code,
  group,
}));

export function familyOf(code: string): Family | undefined {
  return FAMILIES.find((f) => f.code === code.toUpperCase());
}
