// Measured mining speeds of the seven mainnet launch tables, for the mining guide. One machine only: stated with its limits on the page.

/**
 * Attempts per second, CPU engine then CUDA engine: the median of three passes of tools/benchmark-engines.sh (8 s per engine, nothing else running) on one
 * laptop (24-thread CPU, RTX 5070 Ti Laptop GPU), 2026-12-16. ATM-03 is the repaired GPU engine of the same day. SWX-01 and FIN-01 are the first versions;
 * the launch packages are their second versions, which were not benchmarked.
 */
export const BENCH: ReadonlyArray<{ code: string; cpu: number; gpu: number | null }> = [
  { code: "SWX-04", cpu: 194_352, gpu: 11_120_592 },
  { code: "FIN-01", cpu: 24_604, gpu: 1_168_051 },
  { code: "PHY-12", cpu: 19_991, gpu: 541_503 },
  { code: "SWX-01", cpu: 22_510, gpu: 232_217 },
  { code: "SPA-06", cpu: 3_065, gpu: 121_184 },
  { code: "ATM-04", cpu: 1_081, gpu: 40_118 },
  { code: "ATM-03", cpu: 643, gpu: 2_463 },
];

/** The GPU speed as a multiple of the CPU speed, one decimal; null when there is no CUDA engine. */
export function speedup(cpu: number, gpu: number | null): number | null {
  return gpu === null ? null : Math.round((gpu / cpu) * 10) / 10;
}

