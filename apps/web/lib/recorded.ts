// Recorded blocks, shown only when the live chain cannot be reached, and always labelled as a replay.
// They are real blocks of a recorded devnet run (the acceptance recording, tools/acceptance/fixtures.json),
// not figures made up for the page: height, table, seconds since the first block of the recording, rarity in bits.
// The page never presents them as the live chain and never turns them into a "current height".

const clampMs = (v: number, lo: number, hi: number): number => Math.min(hi, Math.max(lo, v));

export const REPLAY_LABEL = "Replay of recorded blocks";
export const REPLAY_NOTE = "The live chain cannot be reached from here, so this is a replay of blocks recorded on a development network. It is not live.";

/** [height, table id, seconds after the first recorded block, rarity in bits]. Oldest first. */
export const RECORDED_BLOCKS: ReadonlyArray<readonly [height: number, tableId: number, at: number, rarityBits: number]> = [
  [33, 1011, 0, 9.43],
  [34, 8002, 7, 9.62],
  [35, 10001, 24, 9.5],
  [36, 1003, 24, 9.18],
  [37, 1003, 27, 9.37],
  [38, 14001, 28, 9.18],
  [39, 1003, 29, 9.56],
  [40, 6008, 54, 9.43],
  [41, 23012, 56, 9.81],
  [42, 1003, 56, 9.81],
  [43, 1004, 65, 9.37],
  [44, 4001, 74, 9.25],
  [45, 23012, 86, 10],
  [46, 4001, 86, 9.37],
  [47, 1003, 92, 10],
];

/** The last recorded block in full, for the proof panel of the replay state. */
export const RECORDED_TIP = {
  height: 47,
  tableId: 1003,
  hash: "75b87328e70fddad03c08310b5ee712d4bedd65a536b4854209266e6211a7e69",
  nonce: "7c235eccadc7ef166de162b0e351201a0fc0cd6a4277ba9101a20a658477c007",
  traceDigest: "30222bea528495edbf6c6de55014f6470080331e5ad45a4b119f6dbe50a282a5",
  rarityBits: "10.00",
  difficultyBits: "12.02",
} as const;

export interface ReplayStep {
  /** Milliseconds after the replay starts. */
  at: number;
  height: number;
  tableId: number;
  rarityBits: number;
}

/** The recorded blocks as a timeline, with each gap kept between `minGap` and `maxGap` ms so the replay neither stalls nor floods. */
export function replayTimeline(
  recorded: ReadonlyArray<readonly [number, number, number, number]>,
  minGap = 2600,
  maxGap = 7000,
): ReplayStep[] {
  const out: ReplayStep[] = [];
  let at = 0;
  let prev: number | null = null;
  for (const [height, tableId, seconds, rarityBits] of recorded) {
    if (prev !== null) at += clampMs((seconds - prev) * 1000, minGap, maxGap);
    out.push({ at, height, tableId, rarityBits });
    prev = seconds;
  }
  return out;
}

/** A recorded block in full, for the "Watch a proof replayed" piece. */
export interface RecordedProof {
  height: number;
  tableId: number;
  hash: string;
  nonce: string;
  traceDigest: string;
  rarityBits: string;
  difficultyBits: string;
}

/**
 * Real blocks of recorded development-network runs (the acceptance recording, tools/acceptance/fixtures.json, blocks 5, 8, 9, 11 and 12;
 * block 47 is RECORDED_TIP above). Copied as they were served: nothing here is computed or made up. Newest first.
 */
export const RECORDED_PROOFS: readonly RecordedProof[] = [
  RECORDED_TIP,
  {
    height: 12,
    tableId: 23012,
    hash: "e79ae4e45cf5ac74dc559743fe71d6bedabc443ff9f1b581f4c82460f039140d",
    nonce: "189dea4ce947e51c4af2b90b17f25d34c089cefbe30ffe759c3bc445e3b3a68b",
    traceDigest: "44f519e9800edf61ac698e0535829c54e9ba988b4f6b73e3cef82389d08ee4ae",
    rarityBits: "9.00",
    difficultyBits: "12.00",
  },
  {
    height: 11,
    tableId: 1011,
    hash: "abf07b2b3459896028a5bbc821fb70b1135fd513d27de8ef2de88943857900a3",
    nonce: "8c5badd8c5060f2820c86ba48151129aa5547b19358629d614c298fdf5f052d0",
    traceDigest: "984dd85eeeaf09ebc4848489d2affe51cde85165829a4f7ae1fcc3e4cb0682d1",
    rarityBits: "9.18",
    difficultyBits: "12.01",
  },
  {
    height: 9,
    tableId: 8002,
    hash: "b23f3119de3cfaad68d51388be4685616ca7e36f23dfc0fd6b2e7d5719001453",
    nonce: "d0bf54b6ad18e8910aaf1af3066bc01e3a79723c9cf5b95f0a32502bcf18686e",
    traceDigest: "b296b3130f3838defd0b1129463ce0621fbcf228c86237b92e81fbafe105370e",
    rarityBits: "9.12",
    difficultyBits: "12.01",
  },
  {
    height: 8,
    tableId: 1011,
    hash: "4f95f866ce9e3a8301e45be75b2e7ffab95d5e7da3a9cf5125a9737ffcfc1af1",
    nonce: "2ee7f18ebeb464fc09f77d24eb768b38a189a6b17ad13d7fa39830f2ecb05950",
    traceDigest: "866c5254e2d42e487d6c954d60dc63e95f53d733a4f47588f5b58c4bd83c0a1d",
    rarityBits: "9.00",
    difficultyBits: "12.00",
  },
  {
    height: 5,
    tableId: 1003,
    hash: "6fc23ca51fb261b15825922bd7ebf3d8ce8b44820d1adb2745c34e0651e08e14",
    nonce: "42f719102a5ce71004d3d36f46675d2f5efa397be836e7b2fa45c1a2e1733b92",
    traceDigest: "112f511d58648b1120e40f8ad1feb608c893340136be90cb5441e8a0ebce2e53",
    rarityBits: "9.00",
    difficultyBits: "12.00",
  },
];
