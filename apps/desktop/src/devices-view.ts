// Health of each device card: one state, one tone, one sentence that says what is going on and what to do.
// Pure and unit-tested; the cards only draw it.
import type { CpuInfo, GpuInfo } from "./commands.ts";
import type { EngineView } from "./engine-view.ts";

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

/**
 * The state of a graphics card. What the miner does with it comes from the engine view (read from its log): a card whose table has no GPU
 * engine for this computer is not a fault, so the badge says what the processor does instead, in a calm tone.
 */
export function gpuHealth(g: Pick<GpuInfo, "temperature_c">, i: { enabled: boolean; mining: boolean; limitC: number; engine?: EngineView | null }): DeviceHealth {
  if (!i.enabled) return { state: "turned-off", tone: "neutral", label: "Turned off", detail: "Mining does not use this graphics card. Turn it on to use it from the next start." };
  const e = i.engine ?? null;
  if (e && i.mining) {
    if (e.kind === "cpu-no-gpu-engine") return { state: "no-engine", tone: "info", label: "No GPU engine here", detail: "The signed package of the table being mined has no GPU engine that fits this computer, so the processor mines it. This is normal; nothing to fix." };
    if (e.kind === "cpu-faster") return { state: "no-engine", tone: "info", label: "Processor is faster", detail: "On this table the cores are at least as fast as the card, so the miner uses them. The card takes the tables it is faster on." };
    if (e.kind === "cpu-gpu-unusable") return { state: "no-engine", tone: "info", label: "Not used", detail: "The card's engine could not be trusted for this table, so the processor mines it. A recent NVIDIA driver is the one thing worth trying." };
    if (e.kind === "none-card-only") return { state: "no-engine", tone: "warning", label: "Not mined here", detail: "Only the card is on and it has no engine for this table. Switch the processor back on so this table is mined." };
  }
  if (g.temperature_c !== null && g.temperature_c >= i.limitC - HEAT_MARGIN_C) {
    return { state: "near-limit", tone: "warning", label: "Near the limit", detail: `Close to its ${i.limitC} °C limit. Check the airflow, or lower its power limit.` };
  }
  if (i.mining && e?.kind === "gpu") return { state: "mining", tone: "live", label: "Mining", detail: "Mining this table, within its limits." };
  return i.mining
    ? { state: "idle", tone: "neutral", label: "Ready", detail: "Detected. The miner picks the card or the processor for each table, whichever has the faster engine." }
    : { state: "idle", tone: "neutral", label: "Idle", detail: "Not mining. Press Start: for each table the miner picks the card or the processor, whichever has the faster engine." };
}

/** The card shown when no graphics card was found: not an error, the processor mines on its own. */
export const GPU_MISSING: DeviceHealth = {
  state: "missing",
  tone: "neutral",
  label: "Processor only",
  detail: "No graphics card was found, so mining runs on the processor alone: shares and blocks count the same. NVIDIA cards are detected through their driver (nvidia-smi).",
};

/** Threads that mine and the cores of the machine, as the card says it: "8 of 16 threads". */
export function threadsText(cpu: Pick<CpuInfo, "threads" | "cores">): string {
  return `${cpu.threads} of ${cpu.cores} threads`;
}
