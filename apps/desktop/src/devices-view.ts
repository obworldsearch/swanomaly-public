// Health of each device card: one state, one tone, one sentence that says what is going on and what to do.
// Pure and unit-tested; the cards only draw it.
import type { CpuInfo, GpuInfo } from "./commands.ts";

export type DeviceState = "mining" | "idle" | "paused-heat" | "near-limit" | "turned-off" | "no-engine" | "missing";
export type DeviceTone = "live" | "neutral" | "warning" | "info";

export interface DeviceHealth {
  state: DeviceState;
  tone: DeviceTone;
  /** Badge text. */
  label: string;
  /** What is going on and what to do, one sentence. */
  detail: string;
}

/** The thermal guard resumes mining 5 °C under the limit (desktop-core); the card warns inside the same margin. */
export const HEAT_MARGIN_C = 5;

export function cpuHealth(i: { mining: boolean; pausedForHeat: boolean; temperatureC: number | null; limitC: number }): DeviceHealth {
  if (i.pausedForHeat) {
    return { state: "paused-heat", tone: "warning", label: "Paused: too hot", detail: `Mining resumes at ${i.limitC - HEAT_MARGIN_C} °C. Check the fans and the airflow, or lower the power profile.` };
  }
  if (i.mining && i.temperatureC !== null && i.temperatureC >= i.limitC - HEAT_MARGIN_C) {
    return { state: "near-limit", tone: "warning", label: "Near the limit", detail: `At ${i.limitC} °C mining pauses by itself. A lighter power profile keeps it cooler.` };
  }
  if (i.mining) return { state: "mining", tone: "live", label: "Mining", detail: i.temperatureC === null ? "This system does not report the processor temperature to applications, so the limit cannot be watched." : "Running within its temperature limit." };
  return { state: "idle", tone: "neutral", label: "Idle", detail: "Not mining. Press Start to use this processor." };
}

export function gpuHealth(g: Pick<GpuInfo, "engine" | "temperature_c">, i: { enabled: boolean; mining: boolean; limitC: number }): DeviceHealth {
  if (!i.enabled) return { state: "turned-off", tone: "neutral", label: "Turned off", detail: "Mining does not use this graphics card. Turn it on to use it from the next start." };
  if (!g.engine) return { state: "no-engine", tone: "info", label: "No engine yet", detail: "The card is detected, but mining on it is not available yet. The processor keeps mining." };
  if (g.temperature_c !== null && g.temperature_c >= i.limitC - HEAT_MARGIN_C) {
    return { state: "near-limit", tone: "warning", label: "Near the limit", detail: `Close to its ${i.limitC} °C limit. Check the airflow, or lower its power limit.` };
  }
  return i.mining ? { state: "mining", tone: "live", label: "Mining", detail: "Running within its limits." } : { state: "idle", tone: "neutral", label: "Idle", detail: "Not mining." };
}

/** The card shown when no graphics card was found: not an error, the processor mines on its own. */
export const GPU_MISSING: DeviceHealth = {
  state: "missing",
  tone: "neutral",
  label: "Not found",
  detail: "No graphics card was found, so mining runs on the processor alone. NVIDIA cards are detected through their driver (nvidia-smi); installing the current driver is optional.",
};

/** Threads that mine and the cores of the machine, as the card says it: "8 of 16 threads". */
export function threadsText(cpu: Pick<CpuInfo, "threads" | "cores">): string {
  return `${cpu.threads} of ${cpu.cores} threads`;
}
