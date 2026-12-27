// Onboarding as a list of steps (welcome, benchmark, wallet, pool or solo, summary). Pure helpers for the step indicator.
import type { Config } from "./commands.ts";

export const ONBOARDING_STEPS = [
  { id: "welcome", label: "Welcome" },
  { id: "benchmark", label: "Benchmark" },
  { id: "wallet", label: "Wallet" },
  { id: "mode", label: "Pool or solo" },
  { id: "summary", label: "Summary" },
] as const;

export type OnboardingStep = (typeof ONBOARDING_STEPS)[number]["id"];

export function stepIndex(step: OnboardingStep): number {
  return ONBOARDING_STEPS.findIndex((s) => s.id === step);
}

export function nextStep(step: OnboardingStep): OnboardingStep {
  return ONBOARDING_STEPS[Math.min(ONBOARDING_STEPS.length - 1, stepIndex(step) + 1)]!.id;
}

export function previousStep(step: OnboardingStep): OnboardingStep {
  return ONBOARDING_STEPS[Math.max(0, stepIndex(step) - 1)]!.id;
}

/** Where onboarding starts: after the wallet step when this computer already holds a wallet or a payout address. */
export function firstStep(hasWalletOrPayout: boolean): OnboardingStep {
  return hasWalletOrPayout ? "benchmark" : "welcome";
}

export type Mode = "solo" | "pool";

/** The mode of the saved settings: a pool address means pool mining. */
export function modeOf(pool: string | null | undefined): Mode {
  return pool ? "pool" : "solo";
}

/** Whether the pool-or-solo choice can be confirmed: solo needs a wallet or payout address, pool needs the pool address too. */
export function modeReady(mode: Mode, i: { hasPayout: boolean; poolAddress: string; poolNode: string }): boolean {
  if (!i.hasPayout) return false;
  return mode === "solo" || (i.poolAddress.trim().length > 0 && i.poolNode.trim().length > 0);
}

/** What the settings and the keychain say about the wallet of this computer. */
export interface StoredWallet {
  /** A recovery phrase is stored for this network. */
  exists: boolean;
  address?: string | null;
  payout_only?: string | null;
}

/**
 * The wallet step: a stored phrase whose address the settings do not know (settings lost or reset) is only unlocked, which gives the
 * address back; a stored phrase is never offered "Create" or "Import", which would replace it.
 */
export function walletPanel(w: StoredWallet): "choose" | "unlock" | "stored" {
  if (!w.exists) return "choose";
  return w.address ? "stored" : "unlock";
}

/** Whether setup leaves the wallet step out: something is already stored and the miner has an address to pay. */
export function skipsWalletStep(w: StoredWallet): boolean {
  return (w.exists || Boolean(w.payout_only)) && Boolean(w.address || w.payout_only);
}

/** The settings the pool-or-solo step saves. A pool gives the work itself, so it also turns the node on this computer off. */
export function modeConfig(config: Config, mode: Mode, pool: { address: string; node: string }): Config {
  return { ...config, pool: mode === "pool" ? pool.address.trim() : null, node: mode === "pool" ? pool.node.trim() : config.node, local_node: mode === "solo" && config.local_node };
}
