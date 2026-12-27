// Which engine mines each table, and what to tell the person when it is not the graphics card. The miner writes one line per table when it
// picks an engine (the log lines below are the miner's own, in swanomaly-miner); this file reads them. Pure and unit-tested.
//
// "The package has no GPU engine for this host" is not a fault: the signed package of a table carries GPU engines only for some systems
// (CUDA, 64-bit Windows and Linux) and the miner then uses the processor. The sentences here say that, say what still works, and say what
// can be done, if anything, without ever sounding like an error.

export type EngineKind =
  /** The graphics card mines this table. */
  | "gpu"
  /** The processor and the graphics card mine this table at the same time. */
  | "both"
  /** The processor mines: the package has no GPU engine for this computer. */
  | "cpu-no-gpu-engine"
  /** The processor mines: the card has an engine, but the processor is faster for this table. */
  | "cpu-faster"
  /** The processor mines: the card's engine could not be used. */
  | "cpu-gpu-unusable"
  /** The processor mines with the engine of the package (no graphics card involved). */
  | "cpu"
  /** Nothing mines this table here: the card alone was chosen and has no usable engine for it. */
  | "none-card-only"
  /** Nothing mines this table here: no engine for this computer; its blocks are left to other miners. */
  | "none";

export interface EngineEvent {
  /** The table id the line names; null when the line does not name one. */
  table: number | null;
  kind: EngineKind;
}

const TABLE = /\btable=(\d+)/;

/** The engine event of one log line, or null when the line is about something else. */
export function engineEvent(line: string): EngineEvent | null {
  const table = TABLE.exec(line);
  const id = table ? Number(table[1]) : null;
  const is = (re: RegExp) => re.test(line);
  let kind: EngineKind | null = null;
  if (is(/no CUDA engine for this host and processor mining is turned off/i) || is(/GPU engine is not usable and processor mining is turned off/i)) kind = "none-card-only";
  else if (is(/no CUDA engine for this host; mining on the CPU/i)) kind = "cpu-no-gpu-engine";
  else if (is(/GPU engine is not usable; mining on the CPU/i)) kind = "cpu-gpu-unusable";
  else if (is(/CPU engine is faster than the GPU engine/i)) kind = "cpu-faster";
  else if (is(/mining on the processor and the GPU at the same time/i)) kind = "both";
  else if (is(/\bmining on the GPU\b/i) && !is(/mining on the CPU/i)) kind = "gpu";
  else if (is(/no engine for this table; its blocks are left to other miners/i) || is(/package has no engine for this host/i)) kind = "none";
  else if (is(/\bengine loaded from package\b/i) && !is(/on the GPU/i)) kind = "cpu";
  return kind ? { table: id, kind } : null;
}

/** The latest engine event of each table named in the log (the last line wins). */
export function engineByTable(lines: readonly string[]): Map<number, EngineEvent> {
  const out = new Map<number, EngineEvent>();
  for (const l of lines) {
    const e = engineEvent(l);
    if (!e || e.table === null) continue;
    // The plain "engine loaded" line follows the fallback lines of the same pick: it must not hide the reason the card was not used.
    const before = out.get(e.table);
    if (e.kind === "cpu" && before && before.kind.startsWith("cpu-")) continue;
    out.set(e.table, e);
  }
  return out;
}

export type EngineTone = "live" | "info" | "neutral" | "warning";

export interface EngineView {
  kind: EngineKind | "unknown" | "card-off" | "no-card" | "idle";
  tone: EngineTone;
  /** Short badge text. */
  label: string;
  /** One calm sentence: what is going on. */
  headline: string;
  /** What it means for the person, in one or two sentences. */
  detail: string;
  /** What they can do, or null when there is nothing to do. */
  todo: string | null;
}

export interface EngineInput {
  /** The miner is running. */
  mining: boolean;
  /** The engine event of the table being mined, when the log has one. */
  event: EngineEvent | null;
  /** Graphics cards found on this computer. */
  gpuCount: number;
  /** The first card's vendor, for the sentence about non-NVIDIA cards. */
  gpuVendor: string | null;
  gpuEnabled: boolean;
  cpuEnabled: boolean;
  /** Short name of the table, for the sentences. */
  tableName: string | null;
}

const forTable = (n: string | null) => (n ? ` for ${n}` : " for this table");

/** The one answer the dashboard and the Devices screen give about the engine of the table in front of the person. */
export function engineView(i: EngineInput): EngineView {
  if (i.gpuCount === 0) {
    return {
      kind: "no-card",
      tone: "neutral",
      label: "Processor",
      headline: "Mining runs on the processor",
      detail: "No graphics card was found, so the processor does all the work. This is a normal way to mine: shares and blocks count the same.",
      todo: null,
    };
  }
  if (!i.gpuEnabled) {
    return {
      kind: "card-off",
      tone: "neutral",
      label: "Card off",
      headline: "The graphics card is switched off",
      detail: "Mining uses the processor only. Switch the card on to let it mine the tables it has an engine for.",
      todo: null,
    };
  }
  const e = i.event;
  if (!i.mining && !e) {
    return {
      kind: "idle",
      tone: "neutral",
      label: "Ready",
      headline: "The engine is chosen when mining starts",
      detail: "For each table the miner checks its signed package and picks the fastest engine that fits this computer, the graphics card or the processor.",
      todo: null,
    };
  }
  if (!e) {
    return {
      kind: "unknown",
      tone: "neutral",
      label: "Automatic",
      headline: "The miner picks the fastest engine for each table",
      detail: "It checks the table's signed package, tries the card and the cores, and uses the faster one. Its choice for this table shows here once the miner has written it to the log.",
      todo: null,
    };
  }
  switch (e.kind) {
    case "gpu":
      return { kind: "gpu", tone: "live", label: "Graphics card", headline: `The graphics card mines${forTable(i.tableName)}`, detail: "The signed package has an engine for this card and it reproduced the reference results before it started.", todo: null };
    case "both":
      return { kind: "both", tone: "live", label: "Processor + card", headline: `The processor and the graphics card mine${forTable(i.tableName)}`, detail: "Both run the engines of the signed package, each checked against the reference results, at the same time.", todo: null };
    case "cpu":
      return { kind: "cpu", tone: "live", label: "Processor", headline: `The processor mines${forTable(i.tableName)}`, detail: "It runs the engine from the signed package of the table, checked against the reference results.", todo: null };
    case "cpu-faster":
      return {
        kind: "cpu-faster",
        tone: "info",
        label: "Processor",
        headline: `The processor is faster${forTable(i.tableName)}`,
        detail: "The miner measured both on this table and the cores were at least as fast as the card, so it uses the cores. The card takes the tables it is faster on.",
        todo: null,
      };
    case "cpu-no-gpu-engine":
      return {
        kind: "cpu-no-gpu-engine",
        tone: "info",
        label: "Processor",
        headline: `No GPU engine${forTable(i.tableName)}, the processor mines it`,
        detail: `The signed package of this table carries GPU engines only for NVIDIA cards (CUDA) on 64-bit Windows and Linux, and has none that fits this computer. Nothing is wrong: the processor mines, and shares and blocks count the same.${i.gpuVendor && i.gpuVendor.toLowerCase() !== "nvidia" ? ` Your card is made by ${i.gpuVendor}; only NVIDIA cards can be used.` : ""}`,
        todo: "There is nothing to install: engines come inside the package. Keep the processor switched on.",
      };
    case "cpu-gpu-unusable":
      return {
        kind: "cpu-gpu-unusable",
        tone: "info",
        label: "Processor",
        headline: `The card could not be used${forTable(i.tableName)}, the processor mines it`,
        detail: "The GPU engine did not start or did not reproduce the reference results, so the miner did not trust it and used the processor. Mining is not affected.",
        todo: "Updating the NVIDIA driver and restarting mining is the one thing worth trying. Copy the diagnostics if it keeps happening.",
      };
    case "none-card-only":
      return {
        kind: "none-card-only",
        tone: "warning",
        label: "Not mined here",
        headline: `This table is not mined: the card alone has no engine${forTable(i.tableName)}`,
        detail: "Only the graphics card is switched on, and it cannot mine this table. The miner waits for a table it can mine, so this computer finds fewer blocks.",
        todo: "Switch the processor back on, then start mining again.",
      };
    case "none":
      return {
        kind: "none",
        tone: "info",
        label: "Left to others",
        headline: `No engine${forTable(i.tableName)} on this computer`,
        detail: "The miner has no engine for this table here, so it leaves the block to other miners and tries again at the next draw.",
        todo: null,
      };
  }
}

/** A short label for a table row: which engine mines it. */
export function engineBadge(kind: EngineKind | undefined): { text: string; tone: EngineTone } {
  switch (kind) {
    case "gpu":
      return { text: "Card", tone: "live" };
    case "both":
      return { text: "Card + processor", tone: "live" };
    case "cpu":
    case "cpu-faster":
    case "cpu-no-gpu-engine":
    case "cpu-gpu-unusable":
      return { text: "Processor", tone: "neutral" };
    case "none":
    case "none-card-only":
      return { text: "Not mined here", tone: "warning" };
    default:
      return { text: "Not seen yet", tone: "neutral" };
  }
}
