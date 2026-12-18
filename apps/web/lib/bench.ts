// Measured mining speeds of the launch tables, for the mining guide. One machine only: stated with its limits on the page.

/** Attempts per second, CPU engine then CUDA engine, measured on one machine (24-thread CPU, laptop RTX 5070 Ti, 8 s per engine, 2026-12-10). */
export const BENCH: ReadonlyArray<{ code: string; cpu: number; gpu: number | null }> = [
  { code: "FIN-01", cpu: 25_446, gpu: 1_189_259 },
  { code: "ENE-01", cpu: 257_018, gpu: 1_425_548 },
  { code: "PHY-12", cpu: 20_543, gpu: 541_347 },
  { code: "SWX-01", cpu: 24_379, gpu: 236_103 },
  { code: "MTH-02", cpu: 9_591, gpu: 103_223 },
  { code: "ATM-04", cpu: 1_113, gpu: 41_014 },
  { code: "GEO-08", cpu: 2_330, gpu: 26_305 },
  { code: "SPA-02", cpu: 1_148, gpu: 11_034 },
  { code: "OCE-01", cpu: 357, gpu: 3_077 },
  { code: "CYB-01", cpu: 11_799, gpu: 9_318 },
  { code: "ATM-03", cpu: 411, gpu: null },
];


/** The GPU speed as a multiple of the CPU speed, one decimal; null when there is no CUDA engine. */
export function speedup(cpu: number, gpu: number | null): number | null {
  return gpu === null ? null : Math.round((gpu / cpu) * 10) / 10;
}

