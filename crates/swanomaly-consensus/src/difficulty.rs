//! Hierarchical ASERT difficulty (§6.8, Appendix A.2).
//!
//! Difficulty is total bits L in bit units (1/65,536 bit, `i64`). The probability that one
//! attempt wins a block is about 2^−L. L is split into rarity bits b (checked privately against
//! the table's calibration curve) and hash bits L − b (checked publicly against the ticket).

use ruint::aliases::{U256, U512};
use swanomaly_fixmath::log2_fixed;
use swanomaly_primitives::params::{
    ASERT_HALF_LIFE, BIT_UNIT, C_T_CLAMP, C_T_DIVISOR, CAL_STEP, DT_CLAMP_MAX, DT_CLAMP_MIN, L_MAX, L_MIN,
    SHARE_HASH_OFFSET, SHARE_RARITY_OFFSET, STALL_RELIEF_GRACE, STALL_RELIEF_STEP, TARGET_BLOCK_TIME, U_T_CLAMP,
    U_T_DIVISOR, WORK_OFFSET_MAX, WORK_REF_CYCLES,
};
use swanomaly_primitives::state::DifficultyAnchor;

/// Floor division of `i128` by a positive divisor.
const fn floor_div_pos(n: i128, d: i128) -> i128 {
    n.div_euclid(d)
}

/// Global ASERT (§6.8 step 1):
/// `L_h` = `L_a` + ((T × (h − a)) − (t_{h−1} − t_{a−1})) × 65,536 / τ, floored, clamped to
/// [`L_MIN`, `L_MAX`]. Fast blocks raise L; slow blocks lower it.
#[must_use]
pub fn asert_l(anchor: &DifficultyAnchor, height: u64, parent_timestamp: u64) -> i64 {
    asert_l_with(anchor, height, parent_timestamp, ASERT_HALF_LIFE)
}

/// [`asert_l`] with the half-life of the network (ADR 0153: 1,200 s on the mainnet, `Network::asert_half_life`).
#[must_use]
pub fn asert_l_with(anchor: &DifficultyAnchor, height: u64, parent_timestamp: u64, half_life: i64) -> i64 {
    let dh = i128::from(height) - i128::from(anchor.height);
    let dt = i128::from(parent_timestamp) - i128::from(anchor.parent_timestamp);
    let ideal = i128::from(TARGET_BLOCK_TIME) * dh;
    let delta = floor_div_pos((ideal - dt) * i128::from(BIT_UNIT), i128::from(half_life));
    let l = (i128::from(anchor.l) + delta).clamp(i128::from(L_MIN), i128::from(L_MAX));
    // Clamped into the i64 range above.
    i64::try_from(l).unwrap_or(L_MAX)
}

/// The time the global ASERT reads for block h (ADR 0151). Until `activation` it is the parent's timestamp, as before. From
/// `activation` on, a block whose timestamp is more than [`STALL_RELIEF_GRACE`] after its parent's counts the excess, in whole
/// steps of [`STALL_RELIEF_STEP`], as elapsed time: while nobody finds the block, the difficulty keeps falling with the clock,
/// one bit per half-life, and no operator is needed. A block inside the grace behaves exactly as under the old rule. The counted excess is
/// multiplied by `scale` (ADR 0165: 4 on the mainnet, so the difficulty falls one bit per quarter half-life; 1 elsewhere).
#[must_use]
pub fn stall_relief_time(parent_timestamp: u64, timestamp: u64, height: u64, activation: u64, scale: u64) -> u64 {
    if height < activation {
        return parent_timestamp;
    }
    let gap = timestamp.saturating_sub(parent_timestamp);
    let excess = gap.saturating_sub(STALL_RELIEF_GRACE);
    parent_timestamp.saturating_add((excess / STALL_RELIEF_STEP * STALL_RELIEF_STEP).saturating_mul(scale))
}

/// Result of splitting L into rarity and hash bits (§6.8 step 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Split {
    /// Rarity bits b, a multiple of `CAL_STEP`.
    pub rarity_bits: i64,
    /// Hash bits L − b.
    pub hash_bits: i64,
    /// `α_t` × L − `c_t` exceeded `cal_max`: the excess moved to the hash bits and nodes raise a
    /// calibration-extension alert.
    pub calibration_extension_alert: bool,
}

/// b = `clamp(α_t` × L − `c_t`, `cal_min_t`, `cal_max_t`), quantised down to 1/16 bit (§6.8 step 2).
/// `cal_min` and `cal_max` must be multiples of `CAL_STEP` (registry rule, ADR 0010).
#[must_use]
pub fn split(l: i64, alpha_q16: u32, c_t: i64, cal_min: i64, cal_max: i64) -> Split {
    let raw = ((i128::from(alpha_q16) * i128::from(l)) >> 16) - i128::from(c_t);
    let alert = raw > i128::from(cal_max);
    let clamped = raw.clamp(i128::from(cal_min), i128::from(cal_max.max(cal_min)));
    let quantised = clamped - clamped.rem_euclid(i128::from(CAL_STEP));
    let b = i64::try_from(quantised).unwrap_or(cal_min);
    Split { rarity_bits: b, hash_bits: l.saturating_sub(b), calibration_extension_alert: alert }
}

/// Per-table correction (§6.8 step 4), applied when a block of table t is accepted:
/// Δt = `clamp(t_h` − t_{h−1}, 1, 720) s, e = `log2_fixed(floor(Δt` × 65,536 / T)),
/// `c_t` ← `clamp(c_t` + floor(e / 32), −`C_T_CLAMP`, +`C_T_CLAMP`). `C_T_CLAMP` is 0 (DRAFT-0175): the result is always 0.
#[must_use]
pub fn correct_c_t(c_t: i64, timestamp: u64, parent_timestamp: u64) -> i64 {
    let raw_dt = i128::from(timestamp) - i128::from(parent_timestamp);
    let dt = raw_dt.clamp(i128::from(DT_CLAMP_MIN), i128::from(DT_CLAMP_MAX));
    let x = floor_div_pos(dt * i128::from(BIT_UNIT), i128::from(TARGET_BLOCK_TIME));
    let e = log2_fixed(u64::try_from(x).unwrap_or(1));
    let step = e.div_euclid(C_T_DIVISOR);
    c_t.saturating_add(step).clamp(-C_T_CLAMP, C_T_CLAMP)
}

/// Difficulty of the drawn table (ADR 0118): `L_t` = clamp(L + `w_t` + `u_t`, `L_MIN`, `L_MAX`), where L is the
/// global ASERT value, `w_t` the static work offset of the registry entry and `u_t` the self-correcting term in
/// state. Equal expected work (in cycles) for every table.
#[must_use]
pub fn table_l(l: i64, work_offset: i64, u_t: i64) -> i64 {
    l.saturating_add(work_offset).saturating_add(u_t).clamp(L_MIN, L_MAX)
}

/// Self-correcting work term (ADR 0118), applied when a block of table t is accepted:
/// `dc` = clamp(`t_h` − `t_{h−1}`, 1, 720) s, `u_t` ← clamp(`u_t` − floor((`dc` − T) × 65,536 / (T × 64)), ±4 bits).
/// Linear in `dc` on purpose: the mean of an exponential block time is T, so the term rests at the right place
/// (the logarithm of the per-table `c_t` rule has a mean of about −0.82 bit and would not).
#[must_use]
pub fn correct_u_t(u_t: i64, timestamp: u64, parent_timestamp: u64) -> i64 {
    let raw_dt = i128::from(timestamp) - i128::from(parent_timestamp);
    let dt = raw_dt.clamp(i128::from(DT_CLAMP_MIN), i128::from(DT_CLAMP_MAX));
    let num = (dt - i128::from(TARGET_BLOCK_TIME)) * i128::from(BIT_UNIT);
    let step = floor_div_pos(num, i128::from(TARGET_BLOCK_TIME) * i128::from(U_T_DIVISOR));
    let u = (i128::from(u_t) - step).clamp(-i128::from(U_T_CLAMP), i128::from(U_T_CLAMP));
    i64::try_from(u).unwrap_or(0)
}

/// Re-centres the terms of the Active tables, in `table_id` order (ADR 0118): subtracts floor(sum / n) from each, so that
/// their sum ends in [0, n) units. The terms then only move work between tables; the global ASERT keeps the level.
pub fn recentre_u(terms: &mut [i64]) {
    let n = i128::try_from(terms.len()).unwrap_or(0);
    if n == 0 {
        return;
    }
    let sum: i128 = terms.iter().map(|u| i128::from(*u)).sum();
    let mean = floor_div_pos(sum, n);
    for u in terms {
        *u = i64::try_from(i128::from(*u) - mean).unwrap_or(0);
    }
}

/// Static work offset of a registry entry from the measured mean cycles per attempt (ADR 0118):
/// round(log2(`WORK_REF_CYCLES` / cycles)) to a multiple of `CAL_STEP`, within ±8 bits. Registry tooling; a table that
/// costs more than the reference gets a negative offset (easier), a cheaper one a positive offset.
#[must_use]
pub fn work_offset_from_cycles(cycles: u64) -> i64 {
    let cycles = cycles.max(1);
    let ratio_q16 = u128::from(WORK_REF_CYCLES) * u128::from(BIT_UNIT.unsigned_abs()) / u128::from(cycles);
    let x = u64::try_from(ratio_q16).unwrap_or(u64::MAX).max(1);
    let e = log2_fixed(x);
    let rounded = (e + CAL_STEP / 2).div_euclid(CAL_STEP) * CAL_STEP;
    rounded.clamp(-WORK_OFFSET_MAX, WORK_OFFSET_MAX)
}

/// The cubic fixed-point approximation of 2^(frac/65,536) × 65,536 from Bitcoin Cash's
/// aserti3-2d (Appendix A.2).
#[must_use]
fn factor(frac: u64) -> u128 {
    let f = u128::from(frac);
    65_536 + ((195_766_423_245_049 * f + 971_821_376 * f * f + 5_127 * f * f * f + (1u128 << 47)) >> 48)
}

/// `T_hash` for `hash_bits` H (bit units) (Appendix A.2):
/// E = 256 × 65,536 − H, shift = E >> 16, frac = E & 0xFFFF,
/// `T_hash` = min(2^256 − 1, (factor(frac) << shift) >> 16).
#[must_use]
pub fn hash_target(hash_bits: i64) -> U256 {
    if hash_bits <= 0 {
        return U256::MAX;
    }
    let e = 256 * BIT_UNIT - hash_bits;
    if e < 0 {
        return U256::ZERO;
    }
    let shift = usize::try_from(e >> 16).unwrap_or(0);
    let frac = u64::try_from(e & 0xFFFF).unwrap_or(0);
    let wide: U512 = (U512::from(factor(frac)) << shift) >> 16usize;
    if wide > U512::from(U256::MAX) { U256::MAX } else { U256::from_limbs_slice(&wide.as_limbs()[..4]) }
}

/// Block hash target `T_hash(L − b)` (§6.7).
#[must_use]
pub fn block_target(l: i64, rarity_bits: i64) -> U256 {
    hash_target(l.saturating_sub(rarity_bits))
}

/// Share hash target `T_hash(L − b − 2 bits)` (§6.7).
#[must_use]
pub fn share_target(l: i64, rarity_bits: i64) -> U256 {
    // Open lottery (`rarity_bits` = 0): no rarity to relax, so the whole share advantage is on the hash and a share stays 64 times easier.
    let offset = if rarity_bits == 0 { SHARE_HASH_OFFSET + SHARE_RARITY_OFFSET } else { SHARE_HASH_OFFSET };
    hash_target(l.saturating_sub(rarity_bits).saturating_sub(offset))
}

/// Rarity level of the share condition: `Cal_t(b − 4 bits)` (§6.7).
#[must_use]
pub const fn share_rarity_bits(rarity_bits: i64) -> i64 {
    rarity_bits - SHARE_RARITY_OFFSET
}

/// Block work for fork choice: floor(2^(L / 65,536)) as a 256-bit integer, with the same
/// factor method (Appendix A.2, §6.9).
#[must_use]
pub fn work(l: i64) -> U256 {
    if l < 0 {
        return U256::ZERO;
    }
    let shift = usize::try_from(l >> 16).unwrap_or(0);
    let frac = u64::try_from(l & 0xFFFF).unwrap_or(0);
    if shift >= 256 {
        return U256::MAX;
    }
    let wide: U512 = (U512::from(factor(frac)) << shift) >> 16usize;
    if wide > U512::from(U256::MAX) { U256::MAX } else { U256::from_limbs_slice(&wide.as_limbs()[..4]) }
}

/// Interprets a ticket hash as a 256-bit big-endian integer (§6.6).
#[must_use]
pub fn ticket_value(ticket: &[u8; 32]) -> U256 {
    U256::from_be_bytes(*ticket)
}

/// ticket < target.
#[must_use]
pub fn meets(ticket: &[u8; 32], target: &U256) -> bool {
    ticket_value(ticket) < *target
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use swanomaly_primitives::params::ALPHA_DEFAULT_Q16;

    const ANCHOR: DifficultyAnchor =
        DifficultyAnchor { height: 1_000, l: 30 * BIT_UNIT, parent_timestamp: 1_800_000_000 };

    #[test]
    fn asert_on_schedule_keeps_l() {
        for k in 0..500u64 {
            assert_eq!(asert_l(&ANCHOR, 1_000 + k, 1_800_000_000 + 120 * k), ANCHOR.l);
        }
    }

    #[test]
    fn the_mainnet_half_life_is_1200_seconds_and_the_others_keep_3600() {
        use swanomaly_primitives::address::Network;
        assert_eq!(Network::Mainnet.asert_half_life(), 1_200);
        assert_eq!(Network::Testnet.asert_half_life(), 3_600);
        assert_eq!(Network::Devnet.asert_half_life(), 3_600);
        assert_eq!(Network::Mainnet.stall_relief_from(), 1);
        assert_eq!(Network::Testnet.stall_relief_from(), 1_618);
        assert_eq!(Network::Devnet.stall_relief_from(), 1_618);
        // One mainnet half-life behind schedule lowers L by exactly one bit; the same delay on the testnet lowers it by a third of a bit.
        let late = 1_800_000_000 + 1_200 + 1_200;
        assert_eq!(asert_l_with(&ANCHOR, 1_010, late, Network::Mainnet.asert_half_life()), ANCHOR.l - BIT_UNIT);
        assert_eq!(asert_l_with(&ANCHOR, 1_010, late, Network::Testnet.asert_half_life()), ANCHOR.l - BIT_UNIT / 3 - 1);
        // The unparameterised function is the testnet's.
        assert_eq!(asert_l(&ANCHOR, 1_010, late), asert_l_with(&ANCHOR, 1_010, late, 3_600));
    }

    #[test]
    fn asert_half_life_moves_one_bit() {
        // One half-life (3,600 s) behind schedule lowers L by exactly one bit.
        assert_eq!(asert_l(&ANCHOR, 1_010, 1_800_000_000 + 1_200 + 3_600), ANCHOR.l - BIT_UNIT);
        // One half-life ahead raises it by one bit.
        assert_eq!(asert_l(&ANCHOR, 1_040, 1_800_000_000 + 4_800 - 3_600), ANCHOR.l + BIT_UNIT);
    }

    #[test]
    fn stall_relief_is_inactive_before_its_height_and_inside_the_grace() {
        let p = 1_800_000_000;
        // Before the activation height the parent's timestamp is read, whatever the block's own time.
        assert_eq!(stall_relief_time(p, p + 20_000, 99, 100, 1), p);
        // Inside the grace (and at its edge) the rule is the old one.
        assert_eq!(stall_relief_time(p, p, 100, 100, 1), p);
        assert_eq!(stall_relief_time(p, p + 120, 100, 100, 1), p);
        assert_eq!(stall_relief_time(p, p + STALL_RELIEF_GRACE, 100, 100, 1), p);
        // A timestamp before the parent's cannot add time.
        assert_eq!(stall_relief_time(p, p.saturating_sub(5), 100, 100, 1), p);
        // Never active.
        assert_eq!(stall_relief_time(p, p + 20_000, u64::MAX - 1, u64::MAX, 1), p);
    }

    #[test]
    fn stall_relief_counts_the_excess_in_whole_steps() {
        let p = 1_800_000_000;
        assert_eq!(stall_relief_time(p, p + STALL_RELIEF_GRACE + 1, 100, 100, 1), p);
        assert_eq!(
            stall_relief_time(p, p + STALL_RELIEF_GRACE + STALL_RELIEF_STEP, 100, 100, 1),
            p + STALL_RELIEF_STEP
        );
        assert_eq!(
            stall_relief_time(p, p + STALL_RELIEF_GRACE + 2 * STALL_RELIEF_STEP - 1, 100, 100, 1),
            p + STALL_RELIEF_STEP
        );
    }

    /// The liveness guarantee of the mainnet, pinned (runbook D6 and D7, ADR 0153, ADR 0165 option C): after the grace, the
    /// difficulty asked of the next block falls by exactly one bit for every 300 s of waiting (the half-life of 1,200 s with a relief scale of
    /// 4), so a chain that lost a fraction 2^-k of its hash rate needs about k times 300 s plus the grace to ask what the remaining miners can
    /// find. A change of this table is a change of consensus and needs an ADR.
    #[test]
    fn on_the_mainnet_the_difficulty_falls_one_bit_per_300_seconds_of_waiting() {
        use swanomaly_primitives::address::Network;
        let net = Network::Mainnet;
        assert_eq!((net.asert_half_life(), net.stall_relief_scale()), (1_200, 4));
        assert_eq!((Network::Testnet.stall_relief_scale(), Network::Devnet.stall_relief_scale()), (1, 1));
        let (h, p) = (5_000u64, 1_800_000_000u64);
        let anchor = DifficultyAnchor { height: h - 1, l: 24 * BIT_UNIT, parent_timestamp: p - TARGET_BLOCK_TIME };
        let ask = |wait: u64| {
            let read = stall_relief_time(p, p + wait, h, net.stall_relief_from(), net.stall_relief_scale());
            asert_l_with(&anchor, h, read, net.asert_half_life())
        };
        let on_schedule = ask(0);
        assert_eq!(on_schedule, 24 * BIT_UNIT);
        // Nothing moves inside the grace.
        assert_eq!(ask(STALL_RELIEF_GRACE), on_schedule);
        // 300 s after the grace: one bit. 600 s: two bits. Ten bits at 3,000 s.
        for k in 1..=10i64 {
            let wait = STALL_RELIEF_GRACE + 300 * u64::try_from(k).unwrap();
            assert_eq!(on_schedule - ask(wait), k * BIT_UNIT, "{k} bits of relief");
        }
        // The relief never raises the difficulty, and a longer wait never asks more.
        let mut last = on_schedule;
        for wait in (0..40_000u64).step_by(37) {
            let now = ask(wait);
            assert!(now <= last);
            last = now;
        }
    }

    /// The scale multiplies the counted waiting time and nothing else: with a scale of 1 the rule is the one of ADR 0151.
    #[test]
    fn the_relief_scale_multiplies_the_counted_wait_only() {
        let p = 1_800_000_000;
        for g in [0u64, 599, 600, 601, 659, 660, 5_000] {
            let one = stall_relief_time(p, p + g, 100, 100, 1) - p;
            assert_eq!(stall_relief_time(p, p + g, 100, 100, 4) - p, 4 * one, "gap {g}");
        }
        assert_eq!(stall_relief_time(p, p + 5_000, 99, 100, 4), p, "still off before its height");
    }

    #[test]
    fn a_four_hour_stall_relaxes_the_difficulty_by_about_four_bits() {
        // The halt of 2026-12-14: 14,928 s between the last block and the next one that would have been needed.
        let anchor = DifficultyAnchor { height: 1_000, l: 20 * BIT_UNIT, parent_timestamp: 1_800_000_000 };
        let p = 1_800_000_000 + TARGET_BLOCK_TIME * 51;
        let on_schedule = asert_l(&anchor, 1_052, p);
        let relieved = asert_l(&anchor, 1_052, stall_relief_time(p, p + 14_928, 1_052, 1_000, 1));
        let relief = on_schedule - relieved;
        assert!((38 * BIT_UNIT / 10..4 * BIT_UNIT).contains(&relief), "{relief}");
        // The relief is exactly what the ASERT would credit for the excess time.
        assert_eq!(
            on_schedule - relieved,
            floor_div_pos(i128::from(14_928 - 600) / 60 * 60 * i128::from(BIT_UNIT), 3_600) as i64
        );
    }

    #[test]
    fn asert_floors_and_clamps() {
        // A block one second late: −65,536/3,600 = −18.2 → floor −19.
        assert_eq!(asert_l(&ANCHOR, 1_001, 1_800_000_000 + 121), ANCHOR.l - 19);
        assert_eq!(asert_l(&ANCHOR, 1_001, 1_800_000_000 + 10_000_000), L_MIN);
        assert_eq!(asert_l(&ANCHOR, 10_000_000, 1_800_000_000), L_MAX);
    }

    #[test]
    fn split_uses_alpha_and_quantises() {
        let s = split(40 * BIT_UNIT, ALPHA_DEFAULT_Q16, 0, 8 * BIT_UNIT, 40 * BIT_UNIT);
        assert_eq!(s.rarity_bits, 30 * BIT_UNIT);
        assert_eq!(s.hash_bits, 10 * BIT_UNIT);
        assert!(!s.calibration_extension_alert);
        // 0.75 × (L = 21 bits + 1 unit) is quantised down to a 1/16-bit step.
        let s = split(21 * BIT_UNIT + 1, ALPHA_DEFAULT_Q16, 0, 8 * BIT_UNIT, 40 * BIT_UNIT);
        assert_eq!(s.rarity_bits % CAL_STEP, 0);
        assert_eq!(s.rarity_bits, 15 * BIT_UNIT + 12 * CAL_STEP);
    }

    #[test]
    fn split_moves_excess_to_hash_bits_and_alerts() {
        let s = split(80 * BIT_UNIT, ALPHA_DEFAULT_Q16, 0, 8 * BIT_UNIT, 40 * BIT_UNIT);
        assert_eq!(s.rarity_bits, 40 * BIT_UNIT);
        assert_eq!(s.hash_bits, 40 * BIT_UNIT);
        assert!(s.calibration_extension_alert);
    }

    /// DRAFT-0175: with the correction held at 0, b never passes L, the hash target is never saturated and a share keeps its two
    /// hash bits of ease, so the block asks exactly L bits and a share exactly L − 6, at every L from the floor up.
    #[test]
    fn the_hash_target_is_never_saturated_from_the_floor_up() {
        let at = |l, c| split(l, ALPHA_DEFAULT_Q16, c, 8 * BIT_UNIT, 40 * BIT_UNIT);
        let floor = at(L_MIN, 0);
        assert_eq!((floor.rarity_bits, floor.hash_bits), (9 * BIT_UNIT, 3 * BIT_UNIT));
        assert_ne!(block_target(L_MIN, floor.rarity_bits), U256::MAX);
        let mut l = L_MIN;
        while l <= 64 * BIT_UNIT {
            // The correction is 0 whatever the block time and whatever was stored.
            let c = correct_c_t(correct_c_t(-4 * BIT_UNIT, 1_001, 1_000), 1_720, 1_000);
            assert_eq!(c, 0);
            let s = at(l, c);
            assert!(s.hash_bits >= l / 4 && s.hash_bits >= SHARE_HASH_OFFSET, "L {l}: hash bits {}", s.hash_bits);
            l += CAL_STEP;
        }
    }

    #[test]
    fn positive_c_t_makes_threshold_easier() {
        let base = split(40 * BIT_UNIT, ALPHA_DEFAULT_Q16, 0, 8 * BIT_UNIT, 40 * BIT_UNIT);
        let eased = split(40 * BIT_UNIT, ALPHA_DEFAULT_Q16, BIT_UNIT, 8 * BIT_UNIT, 40 * BIT_UNIT);
        assert_eq!(eased.rarity_bits, base.rarity_bits - BIT_UNIT);
        assert_eq!(eased.hash_bits, base.hash_bits + BIT_UNIT);
    }

    #[test]
    fn the_per_table_correction_is_held_at_zero() {
        for (timestamp, stored) in
            [(1_120, 0), (1_240, 0), (1_060, 0), (900, 0), (5_000, 0), (1_001, -4 * BIT_UNIT), (1_720, 4 * BIT_UNIT)]
        {
            assert_eq!(correct_c_t(stored, timestamp, 1_000), 0, "block time {timestamp}, stored {stored}");
        }
    }

    #[test]
    fn table_l_adds_offset_and_term_and_clamps() {
        let l = 30 * BIT_UNIT;
        assert_eq!(table_l(l, 0, 0), l);
        assert_eq!(table_l(l, 2 * BIT_UNIT, -BIT_UNIT), 31 * BIT_UNIT);
        assert_eq!(table_l(l, -20 * BIT_UNIT, 0), L_MIN);
        assert_eq!(table_l(L_MAX, 8 * BIT_UNIT, 4 * BIT_UNIT), L_MAX);
    }

    #[test]
    fn u_t_is_unbiased_at_the_target_and_has_the_right_direction() {
        assert_eq!(correct_u_t(0, 1_120, 1_000), 0);
        // Fast block: more work next time (u rises); slow block: less.
        assert!(correct_u_t(0, 1_010, 1_000) > 0);
        assert!(correct_u_t(0, 1_600, 1_000) < 0);
        // One second off the target moves the term by 65,536 / 7,680 = 8.53 units, floored.
        assert_eq!(correct_u_t(0, 1_121, 1_000), -8);
        assert_eq!(correct_u_t(0, 1_119, 1_000), 9);
    }

    #[test]
    fn u_t_clamps_and_uses_the_clamped_interval() {
        let mut u = 0;
        for _ in 0..10_000 {
            u = correct_u_t(u, 1_001, 1_000);
        }
        assert_eq!(u, U_T_CLAMP);
        for _ in 0..10_000 {
            u = correct_u_t(u, 5_000, 1_000);
        }
        assert_eq!(u, -U_T_CLAMP);
        // A timestamp not after the parent counts as one second.
        assert_eq!(correct_u_t(0, 900, 1_000), correct_u_t(0, 1_001, 1_000));
        // Above 720 s the interval is clamped.
        assert_eq!(correct_u_t(0, 9_000, 1_000), correct_u_t(0, 1_720, 1_000));
    }

    #[test]
    fn recentre_leaves_a_sum_in_zero_to_n() {
        let mut t = [3 * BIT_UNIT, BIT_UNIT, -BIT_UNIT + 5, 7];
        recentre_u(&mut t);
        let sum: i64 = t.iter().sum();
        assert!((0..4).contains(&sum), "{sum}");
        let mut empty: [i64; 0] = [];
        recentre_u(&mut empty);
        let mut one = [12_345];
        recentre_u(&mut one);
        assert_eq!(one, [0]);
    }

    #[test]
    fn work_offset_follows_the_cost_ratio() {
        assert_eq!(work_offset_from_cycles(WORK_REF_CYCLES), 0);
        // Half the reference cost: one bit harder; double: one bit easier.
        assert_eq!(work_offset_from_cycles(WORK_REF_CYCLES / 2), BIT_UNIT);
        assert_eq!(work_offset_from_cycles(WORK_REF_CYCLES * 2), -BIT_UNIT);
        // Measured SWX-01 (6.7e5) is about 3.9 bits harder, OCE-01 (3.4e7) about 1.8 bits easier.
        let swx = work_offset_from_cycles(670_000);
        let oce = work_offset_from_cycles(34_000_000);
        assert!((swx - 255_000).abs() < 4_096, "{swx}");
        assert!((oce + 116_000).abs() < 4_096, "{oce}");
        assert_eq!(work_offset_from_cycles(1), WORK_OFFSET_MAX);
        assert_eq!(work_offset_from_cycles(u64::MAX), -WORK_OFFSET_MAX);
        assert_eq!(work_offset_from_cycles(0), WORK_OFFSET_MAX);
        assert_eq!(work_offset_from_cycles(670_000) % CAL_STEP, 0);
    }

    #[test]
    fn hash_target_powers_of_two_are_exact() {
        assert_eq!(hash_target(0), U256::MAX);
        assert_eq!(hash_target(BIT_UNIT), U256::from(1u8) << 255);
        assert_eq!(hash_target(10 * BIT_UNIT), U256::from(1u8) << 246);
        assert_eq!(hash_target(160 * BIT_UNIT), U256::from(1u8) << 96);
    }

    #[test]
    fn hash_target_half_bit_is_close_to_sqrt2() {
        // 2^(256 − 0.5) ≈ 2^255 × 1.41421356; the aserti3-2d cubic is accurate to about 0.013%,
        // and gives factor(32,768) = 92,674, i.e. 1.414093.
        let t = hash_target(BIT_UNIT / 2);
        assert_eq!(factor(32_768), 92_674);
        let lo = (U256::from(1u8) << 255) / U256::from(1_000_000u32) * U256::from(1_413_900u32);
        let hi = (U256::from(1u8) << 255) / U256::from(1_000_000u32) * U256::from(1_414_400u32);
        assert!(t > lo && t < hi);
    }

    #[test]
    fn share_is_four_times_easier_on_hash() {
        let block = block_target(30 * BIT_UNIT, 20 * BIT_UNIT);
        let share = share_target(30 * BIT_UNIT, 20 * BIT_UNIT);
        assert_eq!(share, block << 2);
        assert_eq!(share_rarity_bits(20 * BIT_UNIT), 16 * BIT_UNIT);
    }

    #[test]
    fn work_values() {
        assert_eq!(work(0), U256::from(1u8));
        assert_eq!(work(12 * BIT_UNIT), U256::from(4_096u32));
        assert_eq!(work(L_MAX), U256::from(1u8) << 160);
    }

    #[test]
    fn ticket_comparison_is_big_endian() {
        let mut t = [0u8; 32];
        t[0] = 0x80;
        assert!(!meets(&t, &hash_target(BIT_UNIT)), "2^255 is not below 2^255");
        t[0] = 0x7f;
        assert!(meets(&t, &hash_target(BIT_UNIT)));
    }

    proptest! {
        #[test]
        fn hash_target_is_monotonic(h in 1i64..(200 * BIT_UNIT)) {
            prop_assert!(hash_target(h + 1) <= hash_target(h));
        }

        #[test]
        fn factor_is_monotonic_and_bounded(f in 0u64..65_535) {
            prop_assert!(factor(f + 1) >= factor(f));
            prop_assert!(factor(f) >= 65_536 && factor(f) < 131_072);
        }

        #[test]
        fn asert_is_monotonic_in_time(k in 1u64..10_000, t1 in 0u64..2_000_000, d in 0u64..100_000) {
            let a = asert_l(&ANCHOR, 1_000 + k, 1_800_000_000 + t1);
            let b = asert_l(&ANCHOR, 1_000 + k, 1_800_000_000 + t1 + d);
            prop_assert!(b <= a);
        }

        #[test]
        fn stall_relief_is_monotone_and_bounded(p in 0u64..2_000_000_000, g1 in 0u64..200_000, d in 0u64..100_000) {
            let a = stall_relief_time(p, p + g1, 100, 100, 1);
            let b = stall_relief_time(p, p + g1 + d, 100, 100, 1);
            prop_assert!(a >= p && a <= p + g1);
            prop_assert!(b >= a);
            prop_assert!(b - a <= d + STALL_RELIEF_STEP);
        }

        // `split` holds for any correction; the rule itself passes 0 since C_T_CLAMP is 0 (DRAFT-0175).
        #[test]
        fn split_invariants(l in L_MIN..L_MAX, c in -4 * BIT_UNIT..4 * BIT_UNIT) {
            let s = split(l, ALPHA_DEFAULT_Q16, c, 8 * BIT_UNIT, 40 * BIT_UNIT);
            prop_assert!(s.rarity_bits >= 8 * BIT_UNIT && s.rarity_bits <= 40 * BIT_UNIT);
            prop_assert_eq!(s.rarity_bits % CAL_STEP, 0);
            prop_assert_eq!(s.rarity_bits + s.hash_bits, l);
        }
    }
}
