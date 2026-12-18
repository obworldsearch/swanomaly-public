// When may the home page's scene move? Kept apart from the scene's geometry so the small loader that
// decides this does not pull the scene's code into the first load.

export interface Signals {
  reducedMotion: boolean;
  saveData: boolean;
  /** navigator.deviceMemory in GB, when the browser says. */
  deviceMemory: number | null;
  /** navigator.hardwareConcurrency, when known. */
  cores: number | null;
  /** Battery below 20 % and not charging. */
  batteryLow: boolean;
  /** No 2D canvas. */
  noCanvas: boolean;
}

export interface Verdict {
  animate: boolean;
  /** Why the scene stays a still image (empty when it animates). */
  reason: string;
}

/** The scene moves only on a machine and a setting that can afford it; otherwise the still image stays. */
export function chooseMode(s: Signals): Verdict {
  if (s.reducedMotion) return { animate: false, reason: "reduced motion" };
  if (s.noCanvas) return { animate: false, reason: "no canvas" };
  if (s.saveData) return { animate: false, reason: "data saver" };
  if (s.batteryLow) return { animate: false, reason: "battery saver" };
  if (s.deviceMemory !== null && s.deviceMemory <= 2) return { animate: false, reason: "low memory" };
  if (s.cores !== null && s.cores <= 2) return { animate: false, reason: "few cores" };
  return { animate: true, reason: "" };
}

interface NavigatorHints {
  deviceMemory?: number;
  hardwareConcurrency?: number;
  connection?: { saveData?: boolean };
  getBattery?: () => Promise<{ level: number; charging: boolean }>;
}

/** Reads what the browser says about the machine. Every hint is optional: a browser that says nothing does not block the scene. */
export async function readSignals(): Promise<Signals> {
  const nav = navigator as Navigator & NavigatorHints;
  let batteryLow = false;
  try {
    const battery = await nav.getBattery?.();
    batteryLow = !!battery && !battery.charging && battery.level < 0.2;
  } catch {
    // no battery information: assume a normal power state
  }
  let noCanvas = false;
  try {
    noCanvas = !document.createElement("canvas").getContext("2d");
  } catch {
    noCanvas = true;
  }
  return {
    reducedMotion: matchMedia("(prefers-reduced-motion: reduce)").matches,
    saveData: nav.connection?.saveData === true,
    deviceMemory: typeof nav.deviceMemory === "number" ? nav.deviceMemory : null,
    cores: typeof nav.hardwareConcurrency === "number" ? nav.hardwareConcurrency : null,
    batteryLow,
    noCanvas,
  };
}
