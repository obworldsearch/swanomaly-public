"""Known-answer tests for the specification's building blocks (values from RFCs and the node's tests)."""

import hashlib

import pytest

from swanomaly_spec import bech32, crypto
from swanomaly_spec import consensus as c
from swanomaly_spec import hashing as h
from swanomaly_spec import params as p
from swanomaly_spec import schemas as s
from swanomaly_spec.borsh import BorshError

SWNM = 100_000_000


def test_log2_fixed_and_aserti3_2d() -> None:
    assert c.log2_fixed(65_536) == 0
    assert c.log2_fixed(131_072) == 65_536
    assert c.log2_fixed(32_768) == -65_536
    assert c.log2_fixed(65_536 * 3) == 103_872  # log2(3) = 1.58496... x 65,536, floored
    assert c._factor(32_768) == 92_674
    assert c.work(12 * 65_536) == 4_096
    assert c.hash_target(0) == c.U256_MAX
    assert c.hash_target(256 * 65_536 + 1) == 0


def test_asert_and_split() -> None:
    anchor = {"height": 1, "l": 786_432, "parent_timestamp": 1_000}
    assert c.asert_l(anchor, 1, 1_000) == 786_432
    # Ten fast blocks (60 s instead of 120 s) raise L by 600 x 65,536 / 3,600 bit units.
    assert c.asert_l(anchor, 11, 1_600) == 786_432 + 600 * 65_536 // 3_600
    b, alert = c.split(786_432, 49_152, 0, 8 * 65_536, 40 * 65_536)
    assert (b, alert) == (9 * 65_536, False)
    assert c.correct_c_t(0, 1_120, 1_000) == 0
    assert c.correct_c_t(0, 1_720, 1_000) == 0, "the per-table correction is held at 0 (DRAFT-0175)"
    assert c.correct_c_t(-4 * 65_536, 1_001, 1_000) == 0


def test_emission_and_allocation() -> None:
    t = c.default_tokenomics(1)
    # ADR 0140: the miners hold 90% of the subsidy: 1.0 / 2.7 / 6.3 SWNM at 10 SWNM.
    launch = c.allocate(t, 131_400, 10 * SWNM, 0)
    assert (launch["dev_fund"], launch["winner"], launch["round_pool"]) == (SWNM, 270_000_000, 630_000_000)
    assert c.founder_shares(t, launch) == (80_000_000, 20_000_000)
    # ADR 0128: the Development Fund is 10% for life, so the split after block 131,400 is the same as before it.
    a = c.allocate(t, 131_401, 10 * SWNM, 0)
    assert a == {
        "dev_fund": SWNM,
        "dev_fund_base": SWNM,
        "dust": 0,
        "winner": 270_000_000,
        "round_pool": 630_000_000,
        "fee_burn": 0,
    }
    # ADR 0087: 50% -> 100% ramp on testnet and mainnet only (values from the Rust emission tests).
    dev, main = c.default_tokenomics(3), c.default_tokenomics(1)
    assert c.scheduled_subsidy(0, main) == 0
    assert c.scheduled_subsidy(1, dev) == 10 * SWNM
    assert c.scheduled_subsidy(1, main) == 750_011_574
    assert c.scheduled_subsidy(10_800, main) == 875_000_000
    assert c.scheduled_subsidy(21_599, main) == 999_988_425
    assert c.scheduled_subsidy(21_600, main) == 10 * SWNM
    assert c.scheduled_subsidy(1_000_000, main) == 5 * SWNM
    # ADR 0140 amended: the unpaid part of a round pool is carried, never sent to the Development Fund.
    d = p.SHARE_POOL_SLOTS
    per = 651_000_000 // max(512, d)
    assert c.round_payout(651_000_000, 512) == (per, 651_000_000 - per * 512)
    assert c.round_payout(651_000_000, None) == (0, 651_000_000)
    assert c.round_payout(651_000_000, 0) == (0, 651_000_000)
    # ADR 0168, 0177: a share is paid at most pool / SHARE_POOL_SLOTS, whatever the block lists; the unfilled slots are carried.
    for n in (1, 64, 100):
        assert c.round_payout(651_000_000, n) == (651_000_000 // d, 651_000_000 - 651_000_000 // d * n)
    v = {"allocation": 1_000 * SWNM, "start_height": 0, "locked_bps_at_start": 9_000, "duration_blocks": 131_400}
    assert c.locked(v, 0) == 900 * SWNM
    assert c.locked(v, 65_700) == 450 * SWNM


def test_cap_and_unemitted_coins() -> None:
    main, flat = c.default_tokenomics(1), c.default_tokenomics(3)
    lost = c.unemitted(main)
    assert lost == 2_699_875_010_400  # about 27,000 SWNM, never created (brief A.6, ADR 0115)
    assert c.mining_ceiling(main) == p.MINING_CAP - lost
    for top in (21_599, 21_600, 999_999, 6_720_062):
        assert c.mined_through(top, main) + lost == c.mined_through(top, flat)
    assert c.mined_through(6_720_063, main) == c.mining_ceiling(main)
    assert c.subsidy(6_720_064, c.mined_through(6_720_063, main), main) == 0
    assert c.mined_through(6_720_063, flat) == p.MINING_CAP


def test_maturity_and_founder_vesting() -> None:
    m = {"credits": [{"height": 100, "amount": 7}, {"height": 101, "amount": 5}]}
    assert c.immature(m, 819) == 12
    assert c.immature(m, 820) == 5
    assert c.immature(m, 821) == 0
    assert c.founder_split(SWNM // 2, 6_000) == (30_000_000, 20_000_000)
    t = dict(c.default_tokenomics(1), founder_vesting_blocks=50)
    fv = {"window_amount": 0, "weight": 0, "sponsored": 0}
    minted = [0]
    for height in range(1, 121):
        fv = c.advance_founder_vesting(fv, t, height)
        minted.append(c.founder_vesting_credit(t, height))
    weight = sum(minted[k] * (k + 50 - 120) for k in range(71, 121))
    assert fv["weight"] == weight
    assert c.founder_reserved(fv, t) == weight // 50
    assert c.founder_reserved(dict(fv, sponsored=10**18), t) == 0


def test_loyalty() -> None:
    assert c.loyalty_period(0) is None
    assert c.loyalty_period(7_200) == 0
    assert c.loyalty_period(64_800) == 8
    assert c.loyalty_period(64_801) is None
    assert c.loyalty_bonus({"payout": 400 * SWNM, "periods": 0b1_1100_0111, "bonus": 0}) == 100 * SWNM
    assert c.loyalty_bonus({"payout": 400 * SWNM, "periods": 0b0_0001_1111, "bonus": 0}) == 0
    assert c.loyalty_locked(100 * SWNM, 97_200) == 50 * SWNM


def test_sponsorship() -> None:
    assert c.sponsor(2_880_000_000, 720, 100, 0, 0, 18_000) == (100, 1_440_000_000, 1_440_000_000)
    assert c.sponsor(947 * 720 * 40_000, 720, 100, 0, 0, 18_000) == (947, 947 * 720 * 40_000 // 2, 947 * 720 * 40_000 - 947 * 720 * 40_000 // 2)
    assert c.sponsor(948 * 720 * 40_000, 720, 100, 0, 0, 18_000) == "sponsor_cap_table"
    # ADR 0171: seven equal tables of 100 can be sponsored up to 36 weight each
    assert c.sponsor(36 * 720 * 40_000, 720, 100, 0, 0, 700)[0] == 36
    assert c.sponsor(37 * 720 * 40_000, 720, 100, 0, 0, 700) == "sponsor_cap_table"
    assert c.sponsor(1, 719, 100, 0, 0, 18_000) == "invalid_sponsorship"


def test_ed25519_rfc8032_vector_1_and_strictness() -> None:
    pk = bytes.fromhex("d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a")
    sig = bytes.fromhex(
        "e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e065224901555fb8821590a33bacc61e39701cf9b46bd25bf5f0595bbe24655141438e7a100b"
    )
    assert crypto.ed25519_verify_strict(pk, b"", sig)
    assert not crypto.ed25519_verify_strict(pk, b"x", sig)
    s_plus_l = (int.from_bytes(sig[32:], "little") + crypto.L).to_bytes(32, "little")
    assert not crypto.ed25519_verify_strict(pk, b"", sig[:32] + s_plus_l), "non-canonical S"
    identity = (1).to_bytes(32, "little")
    assert not crypto.ed25519_public_key_ok(identity), "small-order key"


@pytest.mark.parametrize(
    "r_hex",
    [
        "01" + "00" * 31,  # identity, canonical: small order
        "ee" + "ff" * 30 + "7f",  # identity as y = p + 1: non-canonical
    ],
)
def test_ed25519_rejects_small_order_and_non_canonical_r(r_hex: str) -> None:
    # Same vectors as the node (swanomaly-crypto): S = k·a makes [S]B = R + [k]A hold for R = identity,
    # so only the R checks stop them.
    seed = bytes.fromhex("9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60")
    h = bytearray(hashlib.sha512(seed).digest()[:32])
    h[0] &= 248
    h[31] &= 127
    h[31] |= 64
    a = int.from_bytes(h, "little")
    pk = bytes.fromhex("d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a")
    r = bytes.fromhex(r_hex)
    msg = b"R checks"
    k = int.from_bytes(hashlib.sha512(r + pk + msg).digest(), "little") % crypto.L
    s = k * a % crypto.L
    assert crypto._equal(crypto._mul(s, crypto.BASE), crypto._mul(k * a, crypto.BASE)), "equation holds"
    assert not crypto.ed25519_verify_strict(pk, msg, r + s.to_bytes(32, "little"))


def test_merkle_and_state_root() -> None:
    assert h.merkle_root([]) == h.ZERO
    assert h.merkle_root([b"a"]) == h.merkle_leaf(b"a")
    three = h.merkle_root([b"a", b"b", b"c"])
    assert three == h.merkle_node(h.merkle_node(h.merkle_leaf(b"a"), h.merkle_leaf(b"b")), h.merkle_leaf(b"c"))
    assert h.state_root({}) == h.ZERO
    k = h.state_key(0, b"\x00" * 21)
    assert h.state_root({k: b"v"}) == h.merkle_leaf(k + h.tagged_hash(h.STATE_VALUE, b"v"))


def test_bech32m_addresses() -> None:
    payload = h.address_from_key(("Ed25519", bytes(32)))
    a = bech32.encode("dswnm", payload)
    assert a.startswith("dswnm1q")
    assert bech32.decode(a, "dswnm") == payload
    with pytest.raises(ValueError, match="checksum"):
        bech32.decode(a[:-1] + ("q" if a[-1] != "q" else "p"), "dswnm")
    with pytest.raises(ValueError, match="prefix"):
        bech32.decode(a, "swnm")


def test_hybrid_address_and_encodings() -> None:
    """ADR 0134. The address vector is shared with the Rust test hybrid_address_known_vector."""
    key = ("Hybrid", {"ed25519": bytes([7]) * 32, "ml_dsa_65": bytes([9]) * 1952})
    assert h.address_from_key(key).hex() == "01dcc19f3eb74d84b491dc77bc81aca2c49cd9d77f"
    assert len(s.AUTH_KEY.to_bytes(("Ed25519", bytes(32)))) == 33
    assert len(s.AUTH_KEY.to_bytes(key)) == 1 + 32 + 1952
    sig = ("Hybrid", {"ed25519": bytes(64), "ml_dsa_65": bytes(3309)})
    record = {"key_index": 0, "key": key, "signature": sig}
    assert len(s.KEY_SIGNATURE.to_bytes(record)) == 5_360
    assert s.KEY_SIGNATURE.from_bytes(s.KEY_SIGNATURE.to_bytes(record)) == record
    plain = {"key_index": 0, "key": ("Ed25519", bytes(32)), "signature": ("Ed25519", bytes(64))}
    assert len(s.KEY_SIGNATURE.to_bytes(plain)) == 99
    for tag in range(2, 256):  # unknown scheme tags do not decode
        bad = bytes([tag]) + s.AUTH_KEY.to_bytes(("Ed25519", bytes(32)))[1:]
        with pytest.raises(BorshError):
            s.AUTH_KEY.from_bytes(bad)
    # The ML-DSA verifier refuses a signature that is not one (here an all-zero key and signature).
    assert not crypto.ML_DSA.verify(bytes(1952), bytes(32), crypto.TX_ML_DSA_65_CONTEXT, bytes(3309))


def test_borsh_is_strict() -> None:
    entry = {"height": 7, "l": -5, "parent_timestamp": 9}
    raw = s.DIFFICULTY_ANCHOR.to_bytes(entry)
    assert len(raw) == 24
    assert s.DIFFICULTY_ANCHOR.from_bytes(raw) == entry
    with pytest.raises(BorshError):
        s.DIFFICULTY_ANCHOR.from_bytes(raw + b"\x00")
    with pytest.raises(BorshError):
        s.ACCOUNT.from_bytes(bytes(16) + b"\x02")


def test_capped_table_versions() -> None:
    entry = {
        "table_id": (p.FAMILIES.index("TRN") + 1) * 1000 + 6,
        "version": 1,
        "code": b"TRN-06",
        "public_name": "Ship parametric roll",
        "family": b"TRN",
        "cost_class": 0,
        "base_weight": 100,
        "alpha_q16": 49_152,
        "cal_min": 8 * p.BIT_UNIT,
        "cal_max": 16 * p.BIT_UNIT,
        "work_offset": 0,
    }
    assert c.entry_ok(entry)
    assert not c.entry_ok(entry | {"cal_max": 16 * p.BIT_UNIT + p.CAL_STEP})
    assert c.entry_ok(entry | {"version": 2, "cal_max": 40 * p.BIT_UNIT})


def test_work_terms_of_adr_0118_match_the_rust_unit_tests() -> None:
    """Same numbers as `crates/swanomaly-consensus/src/difficulty.rs` (table_l, correct_u_t, recentre_u)."""
    l_bits = 30 * p.BIT_UNIT
    assert c.table_l(l_bits, 0, 0) == l_bits
    assert c.table_l(l_bits, 2 * p.BIT_UNIT, -p.BIT_UNIT) == 31 * p.BIT_UNIT
    assert c.table_l(l_bits, -20 * p.BIT_UNIT, 0) == p.L_MIN
    assert c.table_l(p.L_MAX, 8 * p.BIT_UNIT, 4 * p.BIT_UNIT) == p.L_MAX
    assert c.correct_u_t(0, 1_120, 1_000) == 0
    assert c.correct_u_t(0, 1_121, 1_000) == -8
    assert c.correct_u_t(0, 1_119, 1_000) == 9
    assert c.correct_u_t(0, 900, 1_000) == c.correct_u_t(0, 1_001, 1_000)
    assert c.correct_u_t(0, 9_000, 1_000) == c.correct_u_t(0, 1_720, 1_000)
    u = 0
    for _ in range(10_000):
        u = c.correct_u_t(u, 1_001, 1_000)
    assert u == p.U_T_CLAMP
    terms = c.recentre_u([3 * p.BIT_UNIT, p.BIT_UNIT, -p.BIT_UNIT + 5, 7])
    assert 0 <= sum(terms) < 4
    assert c.recentre_u([]) == []
    assert c.recentre_u([12_345]) == [0]
    entry = {
        "table_id": 12_006,
        "version": 1,
        "code": b"TRN-06",
        "public_name": "Ship parametric roll",
        "family": b"TRN",
        "cost_class": 0,
        "base_weight": 100,
        "alpha_q16": 49_152,
        "cal_min": 8 * p.BIT_UNIT,
        "cal_max": 16 * p.BIT_UNIT,
        "work_offset": 0,
    }
    assert c.entry_ok(entry | {"work_offset": 4 * p.BIT_UNIT})
    assert not c.entry_ok(entry | {"work_offset": 4_097})
    assert not c.entry_ok(entry | {"work_offset": p.WORK_OFFSET_MAX + p.CAL_STEP})
