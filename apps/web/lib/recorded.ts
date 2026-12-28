// Blocks recorded on a development network (tools/acceptance/fixtures.json), for "Watch a proof replayed". Real recorded values, never
// presented as the live chain; the page says so.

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
