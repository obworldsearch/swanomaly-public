// Public protocol constants shown on the website (§6.11, §6.12). Checked against
// crates/swanomaly-primitives/src/params.rs by the tests, so the site cannot drift from the chain.
export const CYGNETS_PER_SWNM = 100_000_000;
/** Supply cap, SWNM. */
export const MAX_SUPPLY_SWNM = 20_000_000;
/** Mining cap before the slow start's skipped coins are taken off, SWNM. */
export const MINING_CAP_SWNM = 19_800_000;
/** Testnet allocation ceiling, SWNM: what is not claimed is never created. */
export const TESTNET_ALLOCATION_SWNM = 200_000;
/** Mainnet slow start (ADR 0087): over this many blocks the subsidy rises to its full value. */
export const SLOW_START_BLOCKS = 21_600;
/** Share of the full subsidy the slow start begins at, basis points. */
export const SLOW_START_INITIAL_BPS = 7_500;
/** Coins the slow start skips, cygnets: never created, and taken off the mining cap. */
export const SLOW_START_UNEMITTED_CYGNETS = 2_699_875_010_400;
/** Most that can ever be mined on mainnet, SWNM. */
export const MAX_MINED_SWNM = MINING_CAP_SWNM - SLOW_START_UNEMITTED_CYGNETS / CYGNETS_PER_SWNM;
/** Block subsidy in era 0, SWNM. */
export const INITIAL_SUBSIDY_SWNM = 10;
/** Blocks per era (the subsidy halves at each new era). */
export const ERA_LENGTH = 1_000_000;
/** Target block time, seconds. */
export const TARGET_BLOCK_TIME = 120;
/** Basis points in a whole. */
export const BPS_DENOMINATOR = 10_000;
/** Permanent Development Fund share of the subsidy, basis points. */
export const DEV_FUND_BPS = 1_000;
/** Development Fund share of the subsidy during the launch fund, basis points (ADR 0099). */
export const LAUNCH_DEV_FUND_BPS = 1_000;
/** The launch fund covers blocks 1..=this height (6 months). */
export const LAUNCH_FUND_BLOCKS = 131_400;
/** Miner portion M of the subsidy, basis points: what the Development Fund does not take (ADR 0140). */
export const MINER_BPS = BPS_DENOMINATOR - DEV_FUND_BPS;
/** Block winner share of the miner portion, basis points. */
export const WINNER_BPS_OF_M = 3_000;
/** Round share pool share of the miner portion, basis points. */
export const ROUND_POOL_BPS_OF_M = 7_000;
/** Burned share of fees, basis points. */
export const FEE_BURN_BPS = 5_000;
/** Most shares paid per round: every node replays each one (ADR 0139). */
export const MAX_PAID_SHARES = 128;
/** Price divisor of the share pool: a listed share is worth pool / 1,024 (ADR 0177). */
export const SHARE_POOL_SLOTS = 1_024;

/** Blocks per day at the target block time. */
export const BLOCKS_PER_DAY = 720;
/** Sponsorship duration bounds, blocks (§6.15). */
export const SPONSOR_DURATION_MIN = 720;
export const SPONSOR_DURATION_MAX = 262_800;

/** Years of one era at the target block time. */
export function eraYears(): number {
  return (ERA_LENGTH * TARGET_BLOCK_TIME) / (365.25 * 24 * 3600);
}
