//! Pins every integer constant of `swanomaly_primitives::params` (a value moves only by an ADR: DRAFT-0173, decided, successor of ADR 0123).
//! A change of any value fails this test until `tests/frozen_params.txt` is changed in the same commit, so that no frozen value moves silently.
//! To bless an intended change (and only after the ADR that decides it): `SWANOMALY_BLESS=1 cargo test -p swanomaly-primitives --test frozen_params`.
#![allow(clippy::cast_lossless, clippy::cast_possible_wrap, clippy::too_many_lines, clippy::format_push_string)]
use swanomaly_primitives::address::Network;
use swanomaly_primitives::params::*;

fn rendered() -> String {
    let mut s = String::new();
    macro_rules! row {
        ($($n:ident),* $(,)?) => { $( s.push_str(&format!("{} = {}\n", stringify!($n), $n as i128)); )* };
    }
    row!(
        CYGNETS_PER_SWNM,
        ADDRESS_VERSION,
        ADDRESS_VERSION_HYBRID,
        ADDRESS_PAYLOAD_LEN,
        ADDRESS_LEN,
        PROTOCOL_VERSION,
        TARGET_BLOCK_TIME,
        MAX_BLOCK_SIZE,
        MEMO_MAX,
        BLOCKS_PER_DAY,
        BIT_UNIT,
        ASERT_HALF_LIFE,
        L_MIN,
        L_MAX,
        ALPHA_DEFAULT_Q16,
        CAL_STEP,
        C_T_DIVISOR,
        C_T_CLAMP,
        U_T_DIVISOR,
        U_T_CLAMP,
        WORK_OFFSET_MAX,
        WORK_REF_CYCLES,
        DT_CLAMP_MIN,
        DT_CLAMP_MAX,
        SHARE_RARITY_OFFSET,
        SHARE_HASH_OFFSET,
        MAX_PAID_SHARES,
        SHARE_POOL_SLOTS,
        SHARE_PRODUCER_BPS,
        BEACON_DEPTH,
        CHECKPOINTS_DEFAULT,
        DESCRIPTOR_MAX,
        MTP_WINDOW,
        MAX_FUTURE_DRIFT,
        STALL_RELIEF_ACTIVATION_HEIGHT,
        MAINNET_ASERT_HALF_LIFE,
        MAINNET_STALL_RELIEF_ACTIVATION_HEIGHT,
        MAINNET_STALL_RELIEF_SCALE,
        STALL_RELIEF_GRACE,
        STALL_RELIEF_STEP,
        RECOMMENDED_CONFIRMATIONS,
        DEEP_REORG_GUARD,
        MAX_SUPPLY,
        TESTNET_ALLOCATION,
        TESTNET_CONVERSION_CAP,
        TESTNET_TSWNM_PER_SWNM,
        VESTING_LOCKED_BPS,
        VESTING_DURATION_BLOCKS,
        LOYALTY_BONUS_BPS,
        LOYALTY_BONUS_MAX,
        LOYALTY_PERIOD_BLOCKS,
        LOYALTY_PERIODS,
        LOYALTY_MIN_PERIODS,
        LOYALTY_WINDOW_BLOCKS,
        LOYALTY_PAYOUT_BLOCKS,
        MINING_CAP,
        INITIAL_SUBSIDY,
        SLOW_START_BLOCKS,
        SLOW_START_INITIAL_BPS,
        REWARD_MATURITY_BLOCKS,
        FOUNDER_OPERATIONS_BPS,
        FOUNDER_VESTING_BLOCKS,
        ERA_LENGTH,
        BPS_DENOMINATOR,
        DEV_FUND_BPS,
        LAUNCH_DEV_FUND_BPS,
        LAUNCH_FUND_BLOCKS,
        WINNER_BPS_OF_M,
        ROUND_POOL_BPS_OF_M,
        FEE_BURN_BPS,
        BASE_FEE_PER_BYTE,
        MIN_RELAY_FEE_PER_BYTE,
        MEMPOOL_MAX_BYTES,
        RBF_MIN_INCREASE_PERCENT,
        SPONSOR_DURATION_MIN,
        SPONSOR_DURATION_MAX,
        SPONSOR_P0,
        SPONSOR_PRICE_SLOPE,
        SPONSOR_CAP_TABLE_BPS,
        SPONSOR_CAP_TOTAL_BPS,
        SPONSOR_BURN_BPS,
        REGISTRY_ACTIVATION_DELAY,
        BASE_WEIGHT_S,
        BASE_WEIGHT_M,
        BASE_WEIGHT_L,
        FAMILY_WEIGHT_BAND_MIN_BPS,
        FAMILY_WEIGHT_BAND_MAX_BPS,
        TESTNET_MIN_BEFORE_ACTIVATION_DAYS,
        HARD_FORK_NOTICE_DAYS,
        COST_CLASS_S_CYCLES,
        COST_CLASS_M_CYCLES,
        COST_CLASS_L_CYCLES,
        ANCHOR_INTERVAL,
        PEERS_OUTBOUND,
        PEERS_INBOUND,
        PRUNED_BODIES,
        SNAPSHOT_INTERVAL,
        ROBUSTNESS_VARIANTS,
        PERSISTENCE_MIN,
        PERSISTENCE_RARITY_OFFSET,
        NOVELTY_K,
        DAILY_CANDIDATES_PPM,
        TRAIN_WINDOW_BLOCKS,
        HELDOUT_LAG_BLOCKS,
        TRAIN_K_DEFAULT,
        TRAIN_H_DEFAULT,
        TRAIN_LR_Q16_DEFAULT,
        TRAIN_CLIP_DEFAULT,
        TRAIN_BASELINE_Q16_DEFAULT,
        TRAIN_K_MAX,
        TRAIN_H_MAX,
        MODEL_MAX_DIM,
        MODEL_MAX_HIDDEN,
        TRAINING_OFF,
        CALIBRATION_MIN_ATTEMPTS,
        GOLDEN_VECTORS_MIN,
        NIGHTLY_DIFFERENTIAL_SEEDS
    );
    for network in Network::ALL {
        s.push_str(&format!(
            "{network:?}: coin_type = {:?}, founder_release_from = {}, asert_half_life = {}, stall_relief_from = {}, stall_relief_scale = {}\n",
            network.coin_type(),
            network.founder_release_from(),
            network.asert_half_life(),
            network.stall_relief_from(),
            network.stall_relief_scale()
        ));
    }
    s
}

#[test]
fn every_frozen_parameter_keeps_its_value() {
    let got = rendered();
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/frozen_params.txt");
    if std::env::var("SWANOMALY_BLESS").is_ok() {
        std::fs::write(path, &got).unwrap();
        return;
    }
    let want = std::fs::read_to_string(path).unwrap().replace("\r\n", "\n");
    assert_eq!(
        got, want,
        "a pinned parameter changed: decide it by an ADR (monetary values are committed not to change), then bless the file"
    );
}
