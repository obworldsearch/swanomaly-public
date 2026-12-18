// Formatting and navigation of the enterprise portal. Pure functions, tested in test/format.test.ts.

/** The label every insight carries (§14.6, §17.5). */
export const INSIGHT_LABEL = "Simulation-based insight. Not a real-world forecast.";

/** Portal screens (§17.5), in navigation order. */
export const NAV: ReadonlyArray<{ href: string; label: string; icon: string }> = [
  { href: "/", label: "Home", icon: "star" },
  { href: "/catalog", label: "Catalog", icon: "ledger" },
  { href: "/campaigns", label: "Campaigns", icon: "envelope" },
  { href: "/studies", label: "Studies", icon: "seal" },
  { href: "/reports", label: "Reports", icon: "ledger" },
  { href: "/datasets", label: "Datasets", icon: "ledger" },
  { href: "/insights", label: "Brain insights", icon: "star" },
  { href: "/alerts", label: "Alerts", icon: "envelope" },
  { href: "/api-access", label: "API", icon: "key" },
  { href: "/team", label: "Team", icon: "key" },
  { href: "/billing", label: "Billing", icon: "ledger" },
  { href: "/audit", label: "Audit log", icon: "ledger" },
  { href: "/support", label: "Support", icon: "envelope" },
];

/** Study states in timeline order (§17.5). */
export const STUDY_STEPS: ReadonlyArray<[string, string]> = [
  ["intake", "Intake"],
  ["security_review", "Security review"],
  ["srb_review", "SRB review"],
  ["build", "Build"],
  ["runs", "Runs"],
  ["results", "Results"],
];

/** The policy screening of a study request (§11.1, §11.6): any "yes" refuses the request. */
export const PROHIBITED: ReadonlyArray<[string, string]> = [
  ["pathogen-enhancement", "Does the study increase the transmissibility, virulence, host range, immune escape or drug resistance of a pathogen, or design a pathogen, toxin or protein aimed at harm?"],
  ["cbrn-weapons", "Does it model the effects, dispersal or delivery of chemical, biological, radiological or nuclear weapons, or weapons physics?"],
  ["explosives", "Does it design or optimise explosives, energetic materials or blast effects?"],
  ["attack-planning", "Does it optimise harm against people, crowds, buildings, infrastructure or named targets?"],
  ["cyber-offence", "Does it generate exploits, search for vulnerabilities in real software or systems, or design malware?"],
  ["surveillance", "Does it surveil, profile, de-anonymise or target individuals?"],
  ["manipulation", "Does it build manipulation strategies for elections, real financial markets or disinformation meant for deployment?"],
  ["weapons-systems", "Does it concern weapons systems or autonomous targeting?"],
];

/** Class R templates of the PCC (ADR 0064). */
export const MODELS: ReadonlyArray<[string, string]> = [
  ["portfolio-loss", "Portfolio loss: your assets, vulnerability curves and insurance terms under a compound hazard"],
  ["mean-reverting-stress", "Mean-reverting stress index with jumps: a grid load, a river or reservoir level, a network stress index"],
];

/** Display name of a study state. */
export function stateName(state: string): string {
  const step = STUDY_STEPS.find(([k]) => k === state);
  if (step) return step[1];
  if (state === "rejected") return "Rejected";
  if (state === "withdrawn") return "Withdrawn";
  return state;
}

/** A probability: scientific notation below 0.001, else four decimals. */
export function prob(p: number): string {
  if (!Number.isFinite(p)) return "n/a";
  if (p === 0) return "0";
  return p < 1e-3 ? p.toExponential(2) : p.toFixed(4);
}

/** A model-unit value with thousands separators. */
export function num(v: number): string {
  if (!Number.isFinite(v)) return "n/a";
  return Math.abs(v) >= 1e9 || (Math.abs(v) < 1e-3 && v !== 0) ? v.toExponential(3) : v.toLocaleString("en-GB", { maximumFractionDigits: 4 });
}

/** UTC date and time of unix seconds. */
export function date(unix: number): string {
  return new Date(unix * 1000).toISOString().replace("T", " ").slice(0, 16) + " UTC";
}

/** Minor units of a currency as an amount (12345, "EUR" → "123.45 EUR"). */
export function money(minor: number, currency: string): string {
  const whole = Math.trunc(minor / 100);
  const cents = Math.abs(minor % 100).toString().padStart(2, "0");
  return `${whole.toLocaleString("en-GB")}.${cents} ${currency}`;
}

/** Cygnets as SWNM (1 SWNM = 10^8 cygnets). */
export function swnm(cygnets: number): string {
  return `${(cygnets / 1e8).toLocaleString("en-GB", { maximumFractionDigits: 8 })} SWNM`;
}

/** Usage against a quota, as a percentage string. */
export function share(used: number, quota: number): string {
  if (quota <= 0) return "n/a";
  return `${Math.min(100, Math.round((used / quota) * 100))}%`;
}
