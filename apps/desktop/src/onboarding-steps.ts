// Onboarding as a list of steps (welcome, benchmark, wallet, pool or solo, summary). Pure helpers for the step indicator.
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
