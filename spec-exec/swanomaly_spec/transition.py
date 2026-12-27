"""Block validity (§6.10 in its order of ADR 0139) and the block state transition (ADR 0013).

Validity: encoding, size, version -> parent, height -> time -> flags, table, version, L, b -> tx_root ->
share_root -> ticket (cheap) -> replay of the winning attempt -> execution (transactions, then the paid
shares replayed one by one) -> state_root. Inside a block: transactions in order; the previous round's
share pool paid to the paid shares; this block's subsidy and fee allocation (ADR 0140); the drawn table's
c_t correction; the changes scheduled for h + 1. Error codes mirror the node's `BlockError` variants.
"""

from __future__ import annotations

import itertools
from dataclasses import dataclass, field
from typing import Any

from . import consensus as c
from . import hashing as h
from . import params as p
from . import schemas as s
from . import train as tr
from .execution import (
    BURN,
    DEV_FUND_VESTING,
    TxError,
    apply,
    apply_scheduled_registry,
    end_sponsorship,
    release_sponsorships,
)
from .replay import Replay, ReplayError, stand_in
from .state import State


class BlockError(Exception):
    def __init__(self, code: str) -> None:
        super().__init__(code)
        self.code = code


def block_hash(header: dict[str, Any]) -> bytes:
    return h.tagged_hash(h.BLOCK, s.BLOCK_HEADER.to_bytes(header))


def template_hash(header: dict[str, Any]) -> bytes:
    return h.tagged_hash(h.TEMPLATE, s.TEMPLATE.to_bytes(header))


def tx_root(txs: list[dict[str, Any]]) -> bytes:
    return h.merkle_root([s.SIGNED_TRANSACTION.to_bytes(t) for t in txs])


def share_root(leaves: list[dict[str, Any]]) -> bytes:
    return h.merkle_root([s.SHARE_LEAF.to_bytes(x) for x in leaves])


@dataclass
class Chain:
    """Best chain from genesis: what the state does not hold (ancestor hashes and times)."""

    chain_id: int
    genesis_hash: bytes
    headers: list[dict[str, Any]] = field(default_factory=list)
    hashes: list[bytes] = field(default_factory=list)
    # ADR 0158: first height at which the unlocked coins of DEV_FUND_VESTING move to DEV_FUND
    # (1 on the mainnet, never elsewhere).
    founder_release_from: int = 2**64 - 1
    # ADR 0151, ADR 0153, ADR 0165: the stall relief height and scale and the ASERT half-life of the network
    # (never active, 1, 3,600 s on the devnet; height 1, 4, 1,200 s on the mainnet).
    stall_relief_from: int = 2**64 - 1
    stall_relief_scale: int = 1
    asert_half_life: int = p.ASERT_HALF_LIFE

    def ancestors(self) -> list[bytes]:
        return self.hashes[::-1][: p.BEACON_DEPTH]

    def timestamps(self) -> list[int]:
        return [x["timestamp"] for x in self.headers[::-1][: p.MTP_WINDOW]]

    def heldout_anchor(self) -> bytes | None:
        """Hash of the block 720 below the next block (anchor of the held-out seeds, ADR 0142); None below 720."""
        lag = self.parent["height"] + 1 - p.HELDOUT_LAG_BLOCKS
        return self.hashes[lag] if lag >= 0 else None

    @property
    def parent(self) -> dict[str, Any]:
        return self.headers[-1]


def expected_fields(state: State, chain: Chain, timestamp: int) -> dict[str, Any]:
    height = chain.parent["height"] + 1
    ancestors = c.beacon_input(chain.ancestors(), chain.genesis_hash)
    table_id = c.draw(ancestors, state.draw_candidates())
    table = state.table(table_id) if table_id is not None else None
    if table is None:
        raise BlockError("header:table_id")
    # Global ASERT, then the work of this table: static offset and self-correcting term (ADR 0118).
    e = table["entry"]
    asert_time = c.stall_relief_time(
        chain.parent["timestamp"], timestamp, height, chain.stall_relief_from, chain.stall_relief_scale
    )
    l_global = c.asert_l(state.anchor(), height, asert_time, chain.asert_half_life)
    l_bits = c.table_l(l_global, e["work_offset"], table["u_t"])
    rarity, alert = c.split(l_bits, e["alpha_q16"], table["c_t"], e["cal_min"], e["cal_max"])
    return {
        "table_id": table_id,
        "table_version": e["version"],
        "difficulty_bits": l_bits,
        "rarity_bits": rarity,
        "calibration_extension_alert": alert,
    }


# The fields every share of a round must carry (the round the parent block closed).
_ROUND_FIELDS = ("height", "prev_hash", "table_id", "table_version", "difficulty_bits", "rarity_bits")


def check_share(chain_id: int, block: dict[str, Any], leaf: dict[str, Any], replay: Replay) -> None:
    """One paid share (§6.10 step 6, ADR 0139, ADR 0177): the template is of the round of the block that lists it (same parent,
    height, table, difficulty), the nonce replays to the trace digest it names, and both the score and the ticket
    reach the share threshold."""
    t = leaf["template"]
    if (
        t["version"] != p.PROTOCOL_VERSION
        or t["chain_id"] != chain_id
        or any(t[k] != block[k] for k in _ROUND_FIELDS)
        or t["flags"] != 0
    ):
        raise BlockError("shares")
    th = template_hash(t)
    try:
        replayed = replay(t["table_id"], t["table_version"], c.attempt_seed(th, leaf["nonce"]), t["rarity_bits"])
    except ReplayError as e:
        raise BlockError("shares") from e
    if replayed.trace_digest != leaf["trace_digest"] or not replayed.wins_share:
        raise BlockError("shares")
    ticket = c.ticket(leaf["trace_digest"], th)
    if leaf["ticket"] != ticket or not c.wins_share(ticket, t["difficulty_bits"], t["rarity_bits"]):
        raise BlockError("shares")


def _check_shares(
    chain: Chain, header: dict[str, Any], payouts: list[dict[str, Any]], replay: Replay
) -> int | None:
    """The shares a block lists, of its own round (their number, or None when it lists none), each replayed."""
    if not payouts:
        return None
    keys = [(x["ticket"], x["template"]["miner"]) for x in payouts]
    if (
        len(payouts) > p.MAX_PAID_SHARES
        or any(a >= b for a, b in itertools.pairwise(keys))  # sorted by (ticket, miner), unique
    ):
        raise BlockError("shares")
    for leaf in payouts:
        check_share(chain.chain_id, header, leaf, replay)
    return len(payouts)


def settle_loyalty(st: State) -> None:
    """ADR 0087, brief F.5: at the end of block 64,800 mint +25% for every participant whose address
    earned in at least 6 of the 9 periods; nothing otherwise."""
    total = 0
    for (kind, ident), raw in sorted(st.entries.items()):
        if kind != s.KIND_TESTNET_PARTICIPANT:
            continue
        part = dict(s.TESTNET_PARTICIPANT.from_bytes(raw))
        bonus = c.loyalty_bonus(part)
        if bonus == 0:
            continue
        total += bonus
        part["bonus"] = bonus
        st.put(s.KIND_TESTNET_PARTICIPANT, ident, s.TESTNET_PARTICIPANT, part)
        st.credit(ident, bonus)
    if total > p.LOYALTY_BONUS_MAX:
        raise ValueError("loyalty bonuses above the ceiling")


def training_only_model(st: State, table: dict[str, Any]) -> bool:
    """ADR 0172: a base weight of 0 (never drawn, ADR 0127) and a model in state."""
    ident = table["entry"]["table_id"].to_bytes(4, "little")
    return table["entry"]["base_weight"] == 0 and st.get(s.KIND_MODEL, ident, s.MODEL_RECORD) is not None


def train_block(st: State, chain: Chain, table_id: int, trainer: tr.Trainer) -> None:
    """The training steps of the block, then the close of the held-out windows (ADR 0142, ADR 0172).

    The drawn table is stepped first, then every Active training-only model table in ``table_id`` order.
    """
    height = chain.parent["height"] + 1
    switch = st.get(s.KIND_TRAINING_PARAMS, b"", s.TRAINING_PARAMS)
    if switch is None or height < switch["start_height"]:
        return
    step_model(st, chain, table_id, trainer)
    for table in st.tables():
        ident_of = table["entry"]["table_id"]
        if ident_of != table_id and table["status"] == p.TABLE_ACTIVE and training_only_model(st, table):
            step_model(st, chain, ident_of, trainer)
    if (height + 1) % p.TRAIN_WINDOW_BLOCKS == 0:
        for (kind, ident), raw in sorted(st.entries.items()):
            if kind != s.KIND_MODEL:
                continue
            held = st.get(s.KIND_HELDOUT, ident, s.HELDOUT_RECORD)
            if held is None:
                continue
            mdl = s.MODEL_RECORD.from_bytes(raw)
            frozen = held["frozen"]
            if held["n"] > 0:
                frozen = {
                    "window": held["window"],
                    "first_version": held["first_version"],
                    "model_version": mdl["version"],
                    "score_num": held["score_num"],
                    "baseline_num": held["baseline_num"],
                    "n": held["n"],
                }
            closed = {
                "window": held["window"] + 1,
                "first_version": 0,
                "score_num": 0,
                "baseline_num": 0,
                "n": 0,
                "frozen": frozen,
            }
            st.put(s.KIND_HELDOUT, ident, s.HELDOUT_RECORD, closed)


def step_model(st: State, chain: Chain, table_id: int, trainer: tr.Trainer) -> None:
    """The training step of one table; nothing when it has no model."""
    height = chain.parent["height"] + 1
    ident = table_id.to_bytes(4, "little")
    model = st.get(s.KIND_MODEL, ident, s.MODEL_RECORD)
    if model is None:
        return
    model = dict(model)
    params = dict(model["params"])
    bound = st.get(s.KIND_DATASET, ident, s.DATASET_RECORD)
    train_seeds = tuple(tr.train_seed(chain.hashes[-1], height, table_id, i) for i in range(params["k"]))
    anchor = chain.heldout_anchor()
    heldout_seeds = (
        () if anchor is None else tuple(tr.heldout_seed(anchor, height, table_id, j) for j in range(params["h"]))
    )
    request = tr.TrainRequest(
        table_id=table_id,
        task_version=model["task_version"],
        dim=model["dim"],
        hidden=model["hidden"],
        weights=tuple(model["weights"]),
        params=params,
        train_seeds=train_seeds,
        heldout_seeds=heldout_seeds,
        data_hash=None if bound is None else bound["hash"],
    )
    try:
        out = trainer(request)
    except tr.TrainError as e:
        raise BlockError("train") from e
    if len(out.weights) != len(model["weights"]) or out.n > len(heldout_seeds):
        raise BlockError("train")
    held = st.get(s.KIND_HELDOUT, ident, s.HELDOUT_RECORD)
    held = (
        dict(held)
        if held is not None
        else {
            "window": height // p.TRAIN_WINDOW_BLOCKS,
            "first_version": 0,
            "score_num": 0,
            "baseline_num": 0,
            "n": 0,
            "frozen": None,
        }
    )
    if out.n > 0:
        if held["n"] == 0:
            held["first_version"] = model["version"]
        held["score_num"] += out.score_num
        held["baseline_num"] += out.baseline_num
        held["n"] += out.n
    model["weights"] = list(out.weights)
    model["version"] += 1
    st.put(s.KIND_MODEL, ident, s.MODEL_RECORD, model)
    st.put(s.KIND_HELDOUT, ident, s.HELDOUT_RECORD, held)


def run(
    state: State, chain: Chain, header: dict[str, Any], body: dict[str, Any], replay: Replay, trainer: tr.Trainer
) -> State:
    """Step 9: the state after the block (raises BlockError)."""
    height = chain.parent["height"] + 1
    st = state.copy()
    fees = 0
    for index, stx in enumerate(body["transactions"]):
        try:
            fees += apply(st, chain.chain_id, height, stx)
        except TxError as e:
            raise BlockError(f"transaction:{index}:{e.code}") from e

    # The shares this block lists are paid from the pool at hand (ADR 0177): the builder takes its part of each, the rest goes to the
    # share's miner; what is not paid is carried into this block's pool (ADR 0140 amended).
    # Rewards mature after 720 blocks (ADR 0087).
    totals = st.totals()
    paid = _check_shares(chain, header, body["share_payouts"], replay)
    per_share, carry = c.round_payout(totals["round_pool"], paid)
    listing_fee = per_share * p.SHARE_PRODUCER_BPS // p.BPS
    for leaf in body["share_payouts"]:
        st.credit_reward(leaf["template"]["miner"], per_share - listing_fee, height)
    if paid is not None:
        st.credit_reward(header["miner"], listing_fee * paid, height)

    t = st.tokenomics()
    b = c.subsidy(height, totals["mined_supply"], t)
    alloc = c.allocate(t, height, b, fees)
    operations, vesting = c.founder_shares(t, alloc)
    # ADR 0164: the fund account is the founder's payout address when the genesis has one, else DEV_FUND.
    fund = st.fund_account()
    st.credit_maturing(fund, operations, height)
    st.credit(DEV_FUND_VESTING, vesting)
    if c.founder_vesting_credit(t, height) != vesting:
        raise ValueError("corrupt founder vesting")
    fv = c.advance_founder_vesting(st.founder_vesting(), t, height)
    st.put(s.KIND_FOUNDER_VESTING, b"", s.FOUNDER_VESTING, fv)
    if height >= chain.founder_release_from:
        vesting_account = st.account(DEV_FUND_VESTING)
        release = max(0, vesting_account["balance"] - c.founder_reserved(fv, t) - p.FOUNDER_RELEASE_KEEP)
        if release > 0:
            vesting_account["balance"] -= release
            st.set_account(DEV_FUND_VESTING, vesting_account)
            st.credit(fund, release)
    # Rounding remainders of the split of M and of the fees go to the operations account (ADR 0140).
    st.credit(fund, alloc["dust"])
    st.credit_reward(header["miner"], alloc["winner"], height)
    st.credit(BURN, alloc["fee_burn"])
    st.set_totals(
        {"height": height, "mined_supply": totals["mined_supply"] + b, "round_pool": alloc["round_pool"] + carry}
    )
    if height == p.LOYALTY_WINDOW_BLOCKS:
        settle_loyalty(st)
    release_sponsorships(st, header["table_id"], height)

    table = st.table(header["table_id"])
    if table is None:
        raise BlockError("header:table_id")
    table["c_t"] = c.correct_c_t(table["c_t"], header["timestamp"], chain.parent["timestamp"])
    table["u_t"] = c.correct_u_t(table["u_t"], header["timestamp"], chain.parent["timestamp"])
    st.set_table(table)
    # The terms of all Active tables are re-centred (ADR 0118).
    # A training-only model table is left out (ADR 0172).
    active = [t for t in st.tables() if t["status"] == p.TABLE_ACTIVE and not training_only_model(st, t)]
    for t, u in zip(active, c.recentre_u([t["u_t"] for t in active]), strict=True):
        if t["u_t"] != u:
            t["u_t"] = u
            st.set_table(t)

    for name, change in st.schedule(height + 1):
        if name == "Registry":
            apply_scheduled_registry(st, change)
        elif name == "SponsorshipEnd":
            end_sponsorship(st, change["id"])
    st.delete(s.KIND_SCHEDULE, (height + 1).to_bytes(8, "little"))
    # ADR 0142, ADR 0172: the training steps, after everything else.
    train_block(st, chain, header["table_id"], trainer)
    return st


def validate_block(
    state: State,
    chain: Chain,
    raw: bytes,
    node_clock: int,
    replay: Replay = stand_in,
    trainer: tr.Trainer = tr.stand_in,
) -> tuple[State, dict[str, Any]]:
    """Checks a block in the order of §6.10; returns the new state and the decoded block."""
    try:
        block = s.BLOCK.from_bytes(raw)
    except ValueError as e:
        raise BlockError("encoding") from e
    header, body = block["header"], block["body"]
    parent = chain.parent

    # 1. Encoding, size, version, chain id.
    if len(raw) > p.MAX_BLOCK_SIZE or header["version"] != p.PROTOCOL_VERSION or header["chain_id"] != chain.chain_id:
        raise BlockError("encoding")
    # 2. Parent and height.
    if header["prev_hash"] != chain.hashes[-1] or header["height"] != parent["height"] + 1:
        raise BlockError("parent")
    # 3. Timestamps.
    if c.timestamp_error(header["timestamp"], chain.timestamps(), node_clock) is not None:
        raise BlockError("timestamp")
    # 4. Flags (none is defined), then the draw, version, L and b.
    if header["flags"] & ~p.KNOWN_FLAGS:
        raise BlockError("header:flags")
    exp = expected_fields(state, chain, header["timestamp"])
    for name in ("table_id", "table_version", "difficulty_bits", "rarity_bits"):
        if header[name] != exp[name]:
            raise BlockError(f"header:{name}")
    # 5. tx_root, then 6. share_root (cheap, before any replay).
    if tx_root(body["transactions"]) != header["tx_root"]:
        raise BlockError("tx_root")
    if share_root(body["share_payouts"]) != header["share_root"]:
        raise BlockError("shares")
    # 7. The winning ticket against the hash target.
    th = template_hash(header)
    if not c.wins_block(c.ticket(header["trace_digest"], th), header["difficulty_bits"], header["rarity_bits"]):
        raise BlockError("ticket")
    # 8. Replay of the winning attempt: the digest in the header is the replay's, and the score wins.
    try:
        replayed = replay(
            header["table_id"], header["table_version"], c.attempt_seed(th, header["nonce"]), header["rarity_bits"]
        )
    except ReplayError as e:
        raise BlockError("replay") from e
    if replayed.trace_digest != header["trace_digest"] or not replayed.wins_block:
        raise BlockError("replay")
    # 9. Execution: transactions, the shares of this round (replayed one by one), rewards.
    new_state = run(state, chain, header, body, replay, trainer)
    # 10. State root.
    if new_state.root() != header["state_root"]:
        raise BlockError("state_root")
    return new_state, block


def connect(
    state: State,
    chain: Chain,
    raw: bytes,
    node_clock: int,
    replay: Replay = stand_in,
    trainer: tr.Trainer = tr.stand_in,
) -> State:
    """Validates and connects a block on top of the chain."""
    new_state, block = validate_block(state, chain, raw, node_clock, replay, trainer)
    chain.headers.append(block["header"])
    chain.hashes.append(block_hash(block["header"]))
    return new_state
