// Discovery experience (no Node API here: the signature check is in ./verify.ts, which only a server may import).
// Styles: "@swanomaly/ui/discovery.css", after the design-token CSS.
export * from "./content.ts";
export {
  FIXTURE_MARK,
  LEDGER_VERSION,
  LIMITS as LEDGER_LIMITS,
  Refused,
  SIGN_TAG,
  canonical,
  entryHref,
  entryNumber,
  parseLedger,
  signedText,
  splitSignature,
  type Check,
  type DiscoveryEntry,
  type Estimator,
  type Ledger,
  type LedgerFile,
  type Proofs,
  type Source,
} from "./ledger.ts";
export { DiscoveryPage, type DiscoveryPageProps } from "./DiscoveryPage.tsx";
export { DiscoveryCriteria } from "./DiscoveryCriteria.tsx";
export { DiscoveryPipeline } from "./DiscoveryPipeline.tsx";
export { SelectionBias } from "./SelectionBias.tsx";
export { averages, draw, verdict } from "./logic.ts";
export { Band, Hero, Kinds, LedgerList, LedgerSection, Never, Vault, type Counts } from "./Sections.tsx";
