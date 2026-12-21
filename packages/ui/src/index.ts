// @swanomaly/ui — shared data and helpers of the public apps (§17.7). Components: "@swanomaly/ui/react".
export { swnm, ago, hashrate, oneIn, parseSwnm, plainSwnm, short, utc } from "./format.ts";
export { FAMILIES, FAMILY_NAMES, GROUP_NAMES, familyOf, type Family } from "./families.ts";
export * from "./protocol.ts";
export { THEME_SCRIPT } from "./theme.ts";
export {
  dailyTotals,
  earningLabel,
  earningRows,
  earningsCsv,
  totalOf,
  utcDay,
  type DailyEarnings,
  type EarningKind,
  type EarningRow,
} from "./earnings.ts";
export { ADDRESS_NOTE, pulseModel, sparkPath, spanText, type PulseHistory, type PulseInput, type PulseModel, type PulseNetwork } from "./mobile-pulse.ts";
