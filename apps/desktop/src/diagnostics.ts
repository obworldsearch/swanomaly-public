// Logs and diagnostics: classify and filter log lines, and build the text a person can copy for support.
// The report holds no secret: no recovery phrase, no password, no key, and addresses only in their short form.
import { short } from "@swanomaly/ui";

export type Level = "error" | "warn" | "info";
export type LevelFilter = "all" | "warn" | "error";

export function levelOf(line: string): Level {
  if (/\b(error|failed|failure|panic|refus\w*|could not|cannot)\b/i.test(line)) return "error";
  if (/\b(warn(ing)?|lost|paused|timed out|retry|reconnecting|stopped)\b/i.test(line)) return "warn";
  return "info";
}

/** Lines at the chosen level or above that contain the query (case-insensitive). Order is kept. */
export function filterLines(lines: readonly string[], level: LevelFilter, query: string): string[] {
  const q = query.trim().toLowerCase();
  return lines.filter((l) => {
    const lv = levelOf(l);
    if (level === "error" && lv !== "error") return false;
    if (level === "warn" && lv === "info") return false;
    return q === "" || l.toLowerCase().includes(q);
  });
}

export function countByLevel(lines: readonly string[]): Record<Level, number> {
  const c: Record<Level, number> = { error: 0, warn: 0, info: 0 };
  for (const l of lines) c[levelOf(l)] += 1;
  return c;
}

export interface ReportInput {
  version: string;
  network: string;
  node: string;
  api: string;
  mode: "solo" | "pool";
  walletAddress: string | null;
  cores: number;
  power: string;
  cpuName: string | null;
  gpuNames: readonly string[];
  health: { node: string; api: string } | null;
  miner: { running: boolean; height: number | null; rate: number | null; shares: number; sharesAccepted: number; blocks: number; error: string | null };
  online: boolean;
  /** What the miner says about the engine of the table being mined (one line), when known. */
  engine?: string | null;
  logs: readonly string[];
  generated: string;
}

/** Last lines kept in the report. */
export const REPORT_LINES = 120;

export function diagnosticsReport(i: ReportInput): string {
  const out: string[] = [
    `Swanomaly Miner ${i.version}`,
    `Generated ${i.generated}`,
    "",
    "[Setup]",
    `Network: ${i.network} (${i.mode} mining)`,
    `Node: ${i.node}`,
    `Public API: ${i.api}`,
    `Wallet address: ${i.walletAddress ? short(i.walletAddress, 8) : "none"}`,
    `Power profile: ${i.power}, ${i.cores} cores`,
    `Processor: ${i.cpuName ?? "not reported"}`,
    `Graphics: ${i.gpuNames.length ? i.gpuNames.join(", ") : "none found"}`,
    "",
    "[Connection]",
    `Computer online: ${i.online ? "yes" : "no"}`,
    `Node: ${i.health ? i.health.node : "not checked yet"}`,
    `Public API: ${i.health ? i.health.api : "not checked yet"}`,
    "",
    "[Miner]",
    `Running: ${i.miner.running ? "yes" : "no"}`,
    `Height: ${i.miner.height ?? "unknown"}`,
    `Attempts per second: ${i.miner.rate ?? "unknown"}`,
    `Shares: ${i.miner.sharesAccepted} accepted of ${i.miner.shares} sent`,
    `Blocks found: ${i.miner.blocks}`,
    `Engine: ${i.engine ?? "not reported"}`,
    `Last error: ${i.miner.error ?? "none"}`,
    "",
    `[Log, last ${Math.min(i.logs.length, REPORT_LINES)} lines]`,
    ...i.logs.slice(-REPORT_LINES),
  ];
  return out.join("\n");
}
