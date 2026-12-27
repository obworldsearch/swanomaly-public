"""Consensus rules of §6 with exact integer arithmetic (Python integers never overflow; every
division below is a floor division on non-negative or explicitly floored values)."""

from __future__ import annotations

from typing import Any

from . import hashing as h
from . import params as p

U256_MAX = 2**256 - 1


# --- §6.8 and Appendix A.2 --------------------------------------------------------------------


def log2_fixed(x: int) -> int:
    """Normative: log2 of a positive Q16.16 value, in 1/65,536-bit units, floored (A.2)."""
    assert x > 0
    n = x.bit_length() - 1
    y = (n - 16) << 16
    z = x >> (n - 31) if n >= 31 else x << (31 - n)
    bit = 1 << 15
    for _ in range(16):
        z = (z * z) >> 31
        if z >= 1 << 32:
            z >>= 1
            y += bit
        bit >>= 1
    return y


def stall_relief_time(parent_timestamp: int, timestamp: int, height: int, activation: int, scale: int) -> int:
    """The time the global ASERT reads for block h (ADR 0151, ADR 0165): the parent's timestamp until `activation`;
    then the excess of the gap over the grace, in whole steps and times `scale`, is counted as elapsed time."""
    if height < activation:
        return parent_timestamp
    excess = max(0, timestamp - parent_timestamp - p.STALL_RELIEF_GRACE)
    return parent_timestamp + (excess // p.STALL_RELIEF_STEP * p.STALL_RELIEF_STEP) * scale


def asert_l(anchor: dict[str, Any], height: int, parent_timestamp: int, half_life: int = p.ASERT_HALF_LIFE) -> int:
    """L_h = L_a + ((T x (h - a)) - (t_{h-1} - t_{a-1})) x 65,536 / tau, floored, clamped."""
    ideal = p.TARGET_BLOCK_TIME * (height - anchor["height"])
    dt = parent_timestamp - anchor["parent_timestamp"]
    delta = ((ideal - dt) * p.BIT_UNIT) // half_life
    return int(max(p.L_MIN, min(p.L_MAX, anchor["l"] + delta)))


def split(l_bits: int, alpha_q16: int, c_t: int, cal_min: int, cal_max: int) -> tuple[int, bool]:
    """b = clamp(alpha x L - c_t, cal_min, cal_max) quantised down to 1/16 bit; and the
    calibration-extension alert."""
    raw = ((alpha_q16 * l_bits) >> 16) - c_t
    clamped = max(cal_min, min(max(cal_max, cal_min), raw))
    return clamped - clamped % p.CAL_STEP, raw > cal_max


def correct_c_t(c_t: int, timestamp: int, parent_timestamp: int) -> int:
    dt = max(p.DT_CLAMP_MIN, min(p.DT_CLAMP_MAX, timestamp - parent_timestamp))
    e = log2_fixed((dt * p.BIT_UNIT) // p.TARGET_BLOCK_TIME)
    return max(-p.C_T_CLAMP, min(p.C_T_CLAMP, c_t + e // p.C_T_DIVISOR))


def table_l(l_bits: int, work_offset: int, u_t: int) -> int:
    """ADR 0118: L_t = clamp(L + w_t + u_t, L_MIN, L_MAX)."""
    return max(p.L_MIN, min(p.L_MAX, l_bits + work_offset + u_t))


def correct_u_t(u_t: int, timestamp: int, parent_timestamp: int) -> int:
    """ADR 0118: u_t <- clamp(u_t - floor((dc - T) x 65,536 / (T x 64)), +-4 bits), dc clamped to 1..720 s."""
    dc = max(p.DT_CLAMP_MIN, min(p.DT_CLAMP_MAX, timestamp - parent_timestamp))
    step = ((dc - p.TARGET_BLOCK_TIME) * p.BIT_UNIT) // (p.TARGET_BLOCK_TIME * p.U_T_DIVISOR)
    return max(-p.U_T_CLAMP, min(p.U_T_CLAMP, u_t - step))


def recentre_u(terms: list[int]) -> list[int]:
    """ADR 0118: subtract floor(sum / n) from every term (Active tables in table_id order)."""
    if not terms:
        return terms
    mean = sum(terms) // len(terms)
    return [u - mean for u in terms]


def _factor(frac: int) -> int:
    """Cubic fixed-point 2^(frac/65,536) x 65,536 of Bitcoin Cash's aserti3-2d (A.2)."""
    return 65_536 + ((195_766_423_245_049 * frac + 971_821_376 * frac**2 + 5_127 * frac**3 + 2**47) >> 48)


def hash_target(hash_bits: int) -> int:
    if hash_bits <= 0:
        return U256_MAX
    e = 256 * p.BIT_UNIT - hash_bits
    if e < 0:
        return 0
    return min(U256_MAX, (_factor(e & 0xFFFF) << (e >> 16)) >> 16)


def work(l_bits: int) -> int:
    if l_bits < 0:
        return 0
    if l_bits >> 16 >= 256:
        return U256_MAX
    return min(U256_MAX, (_factor(l_bits & 0xFFFF) << (l_bits >> 16)) >> 16)


# --- §6.5 draw and §6.6 lottery ---------------------------------------------------------------


def beacon_input(ancestors_newest_first: list[bytes], genesis_hash: bytes) -> list[bytes]:
    out = list(ancestors_newest_first[: p.BEACON_DEPTH])
    return out + [genesis_hash] * (p.BEACON_DEPTH - len(out))


def _walk(candidates: list[tuple[int, int]], tag: str, data: bytes) -> int | None:
    """Uniform r in [0, W) from little-endian u64 words of the XOF, rejection above the largest
    multiple of W; then the first table by id whose cumulative weight exceeds r (ADR 0006 row 1)."""
    tables = sorted((t, w) for t, w in candidates if w > 0)
    total = sum(w for _, w in tables)
    if total == 0:
        return None
    limit = (2**64 // total) * total
    offset = 0
    while True:
        v = int.from_bytes(h.tagged_xof(tag, data, length=8, seek=offset), "little")
        offset += 8
        if v < limit:
            r = v % total
            break
    cumulative = 0
    for table_id, weight in tables:
        cumulative += weight
        if cumulative > r:
            return table_id
    return None


def beacon(ancestors: list[bytes]) -> bytes:
    return h.tagged_hash(h.BEACON, b"".join(ancestors))


def draw(ancestors: list[bytes], candidates: list[tuple[int, int]]) -> int | None:
    return _walk(candidates, h.BEACON, b"".join(ancestors))


def attempt_seed(template_hash: bytes, nonce: bytes) -> bytes:
    """seed = H("swanomaly/v1/seed", template_hash || nonce) (§6.6 step 3, ADR 0139: the nonce is public)."""
    return h.tagged_hash(h.SEED, template_hash, nonce)


def ticket(trace_digest: bytes, template_hash: bytes) -> bytes:
    return h.tagged_hash(h.TICKET, trace_digest, template_hash)


def wins_block(ticket_bytes: bytes, l_bits: int, rarity_bits: int) -> bool:
    return int.from_bytes(ticket_bytes, "big") < hash_target(l_bits - rarity_bits)


def wins_share(ticket_bytes: bytes, l_bits: int, rarity_bits: int) -> bool:
    return int.from_bytes(ticket_bytes, "big") < hash_target(l_bits - rarity_bits - p.SHARE_HASH_OFFSET)


# --- §6.11 emission, §6.12 rewards, vesting, §13.6 bonuses ------------------------------------


def default_tokenomics(chain_id: int) -> dict[str, int]:
    """The brief's genesis parameters (ADR 0087); no slow start on devnet."""
    return {
        "slow_start_blocks": 0 if chain_id == p.DEVNET_CHAIN_ID else p.SLOW_START_BLOCKS,
        "slow_start_initial_bps": p.SLOW_START_INITIAL_BPS,
        "founder_operations_bps": p.FOUNDER_OPERATIONS_BPS,
        "founder_vesting_blocks": p.FOUNDER_VESTING_BLOCKS,
        "testnet_ceiling": p.TESTNET_ALLOCATION,
        "testnet_conversion_cap": p.TESTNET_CONVERSION_CAP,
        "testnet_tswnm_per_swnm": p.TESTNET_TSWNM_PER_SWNM,
        "dev_fund_bps": p.DEV_FUND_BPS,
        "launch_dev_fund_bps": p.LAUNCH_DEV_FUND_BPS,
        "launch_fund_blocks": p.LAUNCH_FUND_BLOCKS,
    }


def _era_subsidy(height: int) -> int:
    era = height // p.ERA_LENGTH
    return p.INITIAL_SUBSIDY >> era if era < 64 else 0


def scheduled_subsidy(height: int, t: dict[str, int]) -> int:
    """ADR 0087: floor(INITIAL x (R b0 + h (10,000 - b0)) / (R x 10,000)) during the ramp, then
    INITIAL >> era(h); the genesis block creates no subsidy (ADR 0005)."""
    if height == 0:
        return 0
    r, b0 = t["slow_start_blocks"], min(t["slow_start_initial_bps"], p.BPS)
    if height < r:
        return p.INITIAL_SUBSIDY * (r * b0 + height * (p.BPS - b0)) // (r * p.BPS)
    return _era_subsidy(height)


_RAMP_PREFIX: dict[tuple[int, int], list[int]] = {}


def _ramp_prefix(t: dict[str, int]) -> list[int]:
    """prefix[n] = sum of scheduled(h) for h = 1..n over the ramp (n < R), computed once."""
    key = (t["slow_start_blocks"], t["slow_start_initial_bps"])
    if key not in _RAMP_PREFIX:
        prefix = [0]
        for h in range(1, max(t["slow_start_blocks"], 1)):
            prefix.append(prefix[-1] + scheduled_subsidy(h, t))
        _RAMP_PREFIX[key] = prefix
    return _RAMP_PREFIX[key]


def unemitted(t: dict[str, int]) -> int:
    """Coins the ramp does not emit; never created (ADR 0087)."""
    prefix = _ramp_prefix(t)
    return (len(prefix) - 1) * p.INITIAL_SUBSIDY - prefix[-1]


def mining_ceiling(t: dict[str, int]) -> int:
    return max(0, p.MINING_CAP - unemitted(t))


def subsidy(height: int, mined_before: int, t: dict[str, int]) -> int:
    return min(scheduled_subsidy(height, t), max(0, mining_ceiling(t) - mined_before))


def mined_through(height: int, t: dict[str, int]) -> int:
    """Total mined by the end of block `height` (ramp summed directly, eras in closed form)."""
    r = t["slow_start_blocks"]
    ceiling = mining_ceiling(t)
    prefix = _ramp_prefix(t)
    total = prefix[min(height, len(prefix) - 1)]
    for e in range(64):
        first = max(e * p.ERA_LENGTH, r, 1)
        if first > height:
            break
        last = min((e + 1) * p.ERA_LENGTH - 1, height)
        if first <= last:
            total += (last - first + 1) * _era_subsidy(first)
        if total >= ceiling:
            return ceiling
    return min(total, ceiling)


def _bps(amount: int, bps: int) -> int:
    return amount * bps // p.BPS


def dev_fund_bps_at(t: dict[str, int], height: int) -> int:
    """ADR 0099: the launch-fund rate on blocks 1..=launch_fund_blocks, then the permanent one."""
    if 1 <= height <= t["launch_fund_blocks"]:
        return t["launch_dev_fund_bps"]
    return t["dev_fund_bps"]


def allocate(t: dict[str, int], height: int, b: int, fees: int) -> dict[str, int]:
    dev_fund = _bps(b, dev_fund_bps_at(t, height))
    dev_fund_base = min(_bps(b, t["dev_fund_bps"]), dev_fund)
    m = b - dev_fund
    winner_m = _bps(m, p.WINNER_BPS_OF_M)
    round_pool = _bps(m, p.ROUND_POOL_BPS_OF_M)
    fee_burn = _bps(fees, p.FEE_BURN_BPS)
    fee_winner = _bps(fees, p.BPS - p.FEE_BURN_BPS)
    return {
        "dev_fund": dev_fund,
        "dev_fund_base": dev_fund_base,
        # Rounding remainders of the split of M and of the fees go to the operations account (ADR 0140).
        "dust": (m - winner_m - round_pool) + (fees - fee_burn - fee_winner),
        "winner": winner_m + fee_winner,
        "round_pool": round_pool,
        "fee_burn": fee_burn,
    }


def round_payout(pool: int, paid_count: int | None) -> tuple[int, int]:
    """(per share, carry): each paid share gets floor(pool / max(paid_count, SHARE_POOL_SLOTS)) (ADR 0168, 0177); the
    unpaid part (the remainder, the unfilled slots, or the whole pool when the round has no paid share) is carried
    into the next round pool and stays with the miners (ADR 0140 amended)."""
    if not paid_count:
        return 0, pool
    per = pool // max(paid_count, p.SHARE_POOL_SLOTS)
    return per, pool - per * paid_count


# --- ADR 0087: maturity, founder vesting, testnet program -------------------------------------


def immature(maturing: dict[str, Any], height: int) -> int:
    """Rewards credited in block c are spendable from block c + 720."""
    return sum(cr["amount"] for cr in maturing["credits"] if cr["height"] + p.REWARD_MATURITY_BLOCKS > height)


def founder_split(dev_fund: int, operations_bps: int) -> tuple[int, int]:
    """(operations, vesting): vesting = floor(credit x (10,000 - ops) / 10,000)."""
    vesting = _bps(dev_fund, p.BPS - operations_bps)
    return dev_fund - vesting, vesting


def founder_shares(t: dict[str, int], alloc: dict[str, int]) -> tuple[int, int]:
    """(operations, vesting): only the permanent part is split; the rest goes to operations."""
    vesting = founder_split(alloc["dev_fund_base"], t["founder_operations_bps"])[1]
    return alloc["dev_fund"] - vesting, vesting


def founder_vesting_credit(t: dict[str, int], height: int) -> int:
    if height == 0:
        return 0
    b = subsidy(height, mined_through(height - 1, t), t)
    return founder_shares(t, allocate(t, height, b, 0))[1]


def advance_founder_vesting(fv: dict[str, int], t: dict[str, int], height: int) -> dict[str, int]:
    """End of block h - 1 -> end of block h: weights drop by one, v(h - D) leaves, v(h) enters
    with weight D (closed form, no per-block entries)."""
    d = t["founder_vesting_blocks"]
    out = dict(fv)
    out["weight"] -= out["window_amount"]
    if d > 0 and height > d:
        out["window_amount"] -= founder_vesting_credit(t, height - d)
    v = founder_vesting_credit(t, height)
    if d > 0:
        out["window_amount"] += v
        out["weight"] += v * d
    if out["weight"] < 0 or out["window_amount"] < 0:
        raise ValueError("corrupt founder vesting")
    return out


def founder_reserved(fv: dict[str, int], t: dict[str, int]) -> int:
    d = t["founder_vesting_blocks"]
    locked_now = fv["weight"] // d if d else 0
    return max(0, locked_now - fv["sponsored"])


def locked(vesting: dict[str, Any] | None, height: int) -> int:
    if vesting is None or vesting["duration_blocks"] == 0:
        return 0
    end = vesting["start_height"] + vesting["duration_blocks"]
    remaining = min(max(0, end - height), vesting["duration_blocks"])
    return int(
        vesting["allocation"] * vesting["locked_bps_at_start"] * remaining // (p.BPS * vesting["duration_blocks"])
    )


def loyalty_period(height: int) -> int | None:
    if height == 0 or height > p.LOYALTY_WINDOW_BLOCKS:
        return None
    return (height - 1) // p.LOYALTY_PERIOD_BLOCKS


def loyalty_bonus(participant: dict[str, int]) -> int:
    if bin(participant["periods"]).count("1") >= p.LOYALTY_MIN_PERIODS:
        return _bps(participant["payout"], p.LOYALTY_BONUS_BPS)
    return 0


def loyalty_locked(bonus: int, height: int) -> int:
    end = p.LOYALTY_WINDOW_BLOCKS + p.LOYALTY_PAYOUT_BLOCKS
    remaining = min(max(0, end - height), p.LOYALTY_PAYOUT_BLOCKS)
    return bonus * remaining // p.LOYALTY_PAYOUT_BLOCKS


# --- §6.15 sponsorship ------------------------------------------------------------------------


def sponsor(
    amount: int, duration: int, table_base: int, table_sponsored: int, all_sponsored: int, total: int
) -> tuple[int, int, int] | str:
    """(added weight, burned, to pool), or the name of the violated rule."""
    if not p.SPONSOR_DURATION_MIN <= duration <= p.SPONSOR_DURATION_MAX:
        return "invalid_sponsorship"
    if total == 0:
        return "no_drawable_table"
    price = p.SPONSOR_P0 + p.SPONSOR_P0 * p.SPONSOR_PRICE_SLOPE * table_sponsored // total
    added = amount // (duration * price)
    if added == 0:
        return "invalid_sponsorship"
    total_after = total + added
    if (table_sponsored + added) * p.BPS > total_after * p.SPONSOR_CAP_TABLE_BPS:  # ADR 0171: what sponsors add, not the base weight
        return "sponsor_cap_table"
    if (all_sponsored + added) * p.BPS > total_after * p.SPONSOR_CAP_TOTAL_BPS:
        return "sponsor_cap_total"
    burned = amount * p.SPONSOR_BURN_BPS // p.BPS
    return added, burned, amount - burned


# --- §6.16 registry entries -------------------------------------------------------------------


def entry_ok(e: dict[str, Any]) -> bool:
    try:
        code = e["code"].decode("ascii")
    except UnicodeDecodeError:
        return False
    fam, dash, num = code[:3], code[3:4], code[4:]
    if dash != "-" or fam not in p.FAMILIES or not num.isdigit() or len(num) != 2 or int(num) == 0:
        return False
    table_id = (p.FAMILIES.index(fam) + 1) * 1000 + int(num)
    return (
        table_id == e["table_id"]
        and e["family"] == fam.encode()
        and e["version"] >= 1
        and 0 < len(e["public_name"].encode()) <= p.PUBLIC_NAME_MAX
        and e["cost_class"] in (0, 1, 2)
        # A base weight of 0 is a training-only table (ADR 0127): registered, never drawn.
        and 0 < e["alpha_q16"] <= 1 << 16
        and 0 <= e["cal_min"] < e["cal_max"]
        and e["cal_min"] % p.CAL_STEP == 0
        and e["work_offset"] % p.CAL_STEP == 0
        and abs(e["work_offset"]) <= p.WORK_OFFSET_MAX
        and e["cal_max"] % p.CAL_STEP == 0
        # A capped table version is never asked for more than its calibration can rank (ADR 0103).
        and _within_cap(code, e["version"], e["cal_max"])
    )


def _within_cap(code: str, version: int, cal_max: int) -> bool:
    cap = p.RANKABLE_CAL_MAX_BITS.get((code, version))
    return cap is None or cal_max <= cap * p.BIT_UNIT


# --- §6.9 time and §6.14 fees -----------------------------------------------------------------


def median_time_past(previous_newest_first: list[int]) -> int | None:
    window = sorted(previous_newest_first[: p.MTP_WINDOW])
    return window[len(window) // 2] if window else None


def timestamp_error(timestamp: int, previous_newest_first: list[int], node_clock: int) -> str | None:
    mtp = median_time_past(previous_newest_first)
    if mtp is not None and timestamp <= mtp:
        return "too_old"
    if timestamp > node_clock + p.MAX_FUTURE_DRIFT:
        return "too_far_ahead"
    return None


def minimum_fee(serialised_len: int) -> int:
    return serialised_len * p.BASE_FEE_PER_BYTE
