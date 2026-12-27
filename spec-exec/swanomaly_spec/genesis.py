"""Genesis (§6.11, §6.21, ADR 0005, ADR 0013, ADR 0139) from the node's JSON genesis file (no committee, no sealing)."""

from __future__ import annotations

from typing import Any

from . import bech32
from . import consensus as c
from . import hashing as h
from . import params as p
from . import schemas as s
from .execution import DEV_FUND, DEV_FUND_VESTING, TABLE_COUNCIL, founder_policy_floor, policy_ok
from .state import State
from .transition import Chain, block_hash

NETWORKS = {"mainnet": (1, "swnm"), "testnet": (2, "tswnm"), "devnet": (3, "dswnm")}
CLASSES = ("S", "M", "L")


class GenesisError(ValueError):
    pass


def _hex(value: str, size: int | None = None) -> bytes:
    b = bytes.fromhex(value)
    if size is not None and len(b) != size:
        raise GenesisError(f"expected {size} bytes")
    return b


def _key(text: str) -> tuple[str, Any]:
    """A policy key of the genesis file: 64 hex characters (Ed25519) or ``hybrid:`` + hex of the
    Ed25519 key and the ML-DSA-65 key (ADR 0134)."""
    if text.startswith("hybrid:"):
        body = _hex(text[len("hybrid:") :], 32 + 1952)
        return ("Hybrid", {"ed25519": body[:32], "ml_dsa_65": body[32:]})
    return ("Ed25519", _hex(text, 32))


def _policy(x: dict[str, Any]) -> dict[str, Any]:
    return {"threshold": x["threshold"], "keys": [_key(k) for k in x["keys"]], "required": bytes(x["required"])}


def _entry(t: dict[str, Any]) -> dict[str, Any]:
    return {
        "table_id": t["table_id"],
        "version": t["version"],
        "code": t["code"].encode(),
        "public_name": t["public_name"],
        "family": t["family"].encode(),
        "sigil": t["sigil"],
        "cost_class": CLASSES.index(t["cost_class"]),
        "base_weight": t["base_weight"],
        "alpha_q16": t["alpha_q16"],
        "cal_min": t["cal_min"],
        "cal_max": t["cal_max"],
        "work_offset": t.get("work_offset", 0),
        "manifest_hash": _hex(t["manifest_hash"], 32),
        "package_hash": _hex(t["package_hash"], 32),
        "calibration_commitment": _hex(t["calibration_commitment"], 32),
        "activation_height": 0,
    }


def model_weights(dim: int, hidden: int) -> int:
    """Weights of the integer network: a logistic model, or one ReLU layer then a logit."""
    return dim + 1 if hidden == 0 else hidden * dim + hidden + hidden + 1


def _check_models(training: dict[str, Any], tables: list[dict[str, Any]]) -> None:
    """The models of the genesis (ADR 0142): on registered tables, once each, in bounds, with the right weight count."""
    seen: set[int] = set()
    ids = {t["table_id"] for t in tables}
    for m in training["models"]:
        ok = (
            m["table_id"] in ids
            and m["table_id"] not in seen
            and 1 <= m["dim"] <= p.MODEL_MAX_DIM
            and m["hidden"] <= p.MODEL_MAX_HIDDEN
            and len(m["weights"]) == model_weights(m["dim"], m["hidden"])
            and 1 <= m["k"] <= p.TRAIN_K_MAX
            and m["h"] <= p.TRAIN_H_MAX
            and m["lr_q16"] > 0
            and m["clip"] > 0
            and 0 <= m["baseline_q16"] <= 65_536
        )
        if not ok:
            raise GenesisError(f"model {m['table_id']}")
        seen.add(m["table_id"])


def build(file: dict[str, Any]) -> tuple[State, Chain]:
    """The genesis state and a chain holding the genesis header."""
    chain_id, hrp = NETWORKS[file["network"]]
    strict = file["network"] != "devnet"
    if not p.L_MIN <= file["initial_difficulty_bits"] <= p.L_MAX:
        raise GenesisError("initial difficulty")
    tables = [_entry(t) for t in file["tables"]]
    ids = [t["table_id"] for t in tables]
    if not tables or len(set(ids)) != len(ids) or not all(c.entry_ok(t) for t in tables):
        raise GenesisError("registry")
    # ADR 0172: a training-only model table (base weight 0 and a model) is never mined: no package and no calibration.
    trained = {m["table_id"] for m in (file.get("training") or {}).get("models", [])}
    if strict and any(
        bytes(32) in (t["manifest_hash"], t["package_hash"], t["calibration_commitment"])
        for t in tables
        if not (t["base_weight"] == 0 and t["table_id"] in trained)
    ):
        raise GenesisError("unfilled hashes")
    t = file.get("tokenomics") or c.default_tokenomics(chain_id)
    if not (
        t["slow_start_blocks"] < p.ERA_LENGTH
        and t["slow_start_initial_bps"] <= p.BPS
        and t["founder_operations_bps"] <= p.BPS
        and t["dev_fund_bps"] <= t["launch_dev_fund_bps"]
        and t["launch_dev_fund_bps"] <= p.BPS
        and t["launch_fund_blocks"] <= 64 * p.ERA_LENGTH
        and t["founder_vesting_blocks"] <= 64 * p.ERA_LENGTH
        and t["testnet_ceiling"] <= p.TESTNET_ALLOCATION
        and t["testnet_conversion_cap"] <= t["testnet_ceiling"]
        and t["testnet_tswnm_per_swnm"] > 0
    ):
        raise GenesisError("tokenomics")
    faucet = [(bech32.decode(a["address"], hrp), a["amount"]) for a in file.get("devnet_faucet", [])]
    if file["network"] != "devnet" and faucet:
        raise GenesisError("faucet")
    policies = {k: _policy(file[k]) for k in ("dev_fund_policy", "table_council_policy")}
    excluded = {
        DEV_FUND,
        DEV_FUND_VESTING,
        TABLE_COUNCIL,
        h.protocol_account("SPONSORSHIP_POOL"),
        h.protocol_account("BURN"),
    } | {h.address_from_key(k) for pol in policies.values() for k in pol["keys"]}
    allocations = [(bech32.decode(a["address"], hrp), a["amount"]) for a in file["allocations"]]
    addresses = [a for a, _ in allocations + faucet]
    payouts = sum(amount for _, amount in allocations)
    bonuses = payouts * p.LOYALTY_BONUS_BPS // p.BPS
    if (
        any(amount <= 0 for _, amount in allocations + faucet)
        or len(set(addresses)) != len(addresses)
        or excluded & set(addresses)
        or payouts > t["testnet_conversion_cap"]
        or bonuses > p.LOYALTY_BONUS_MAX
        or payouts + bonuses + sum(amount for _, amount in faucet) > t["testnet_ceiling"]
    ):
        raise GenesisError("allocations")
    if not all(policy_ok(x) for x in policies.values()):
        raise GenesisError("policy")
    # ADR 0176: a mainnet never starts with a founder policy that one lost or stolen key can freeze or take.
    if file["network"] == "mainnet" and not all(founder_policy_floor(x) for x in policies.values()):
        raise GenesisError("weak founder policy")

    training = file.get("training")
    if training and training["models"]:
        _check_models(training, tables)
    st = State()
    st.put(s.KIND_TOKENOMICS, b"", s.TOKENOMICS, t)
    for address, amount in allocations:
        # Brief F.4: 10% at genesis with the 720-block maturity, 90% linear over 131,400 blocks.
        vesting = {
            "allocation": amount,
            "start_height": 0,
            "locked_bps_at_start": p.VESTING_LOCKED_BPS,
            "duration_blocks": p.VESTING_DURATION_BLOCKS,
        }
        at_genesis = amount - c.locked(vesting, 0)
        st.set_account(address, {"balance": 0, "nonce": 0, "multisig": None, "vesting": vesting})
        st.credit_maturing(address, at_genesis, 0)
        st.credit(address, amount - at_genesis)
        st.put(s.KIND_TESTNET_PARTICIPANT, address, s.TESTNET_PARTICIPANT, {"payout": amount, "periods": 0, "bonus": 0})
    for address, amount in faucet:
        st.credit(address, amount)
    for address, key in (
        (DEV_FUND, "dev_fund_policy"),
        (DEV_FUND_VESTING, "dev_fund_policy"),
        (TABLE_COUNCIL, "table_council_policy"),
    ):
        st.set_account(address, {"balance": 0, "nonce": 0, "multisig": policies[key], "vesting": None})
    if file.get("founder_payout"):
        payout = bech32.decode(file["founder_payout"], hrp)
        if payout in excluded:
            raise GenesisError("founder payout is a protocol account")
        st.put(s.KIND_FOUNDER_PAYOUT, b"", s.FOUNDER_PAYOUT_RECORD, {"address": payout})
    for t in tables:
        st.set_table({"entry": t, "status": p.TABLE_ACTIVE, "c_t": 0, "u_t": 0, "sponsored_weight": 0})
    st.put(
        s.KIND_DIFFICULTY_ANCHOR,
        b"",
        s.DIFFICULTY_ANCHOR,
        {"height": 1, "l": file["initial_difficulty_bits"], "parent_timestamp": file["timestamp"]},
    )
    st.set_totals({"height": 0, "mined_supply": 0, "round_pool": 0})
    if training and training["models"]:
        # ADR 0142: the training switch and one model per AI table, at version 0.
        st.put(s.KIND_TRAINING_PARAMS, b"", s.TRAINING_PARAMS, {"start_height": training["start_height"]})
        for m in training["models"]:
            st.put(
                s.KIND_MODEL,
                m["table_id"].to_bytes(4, "little"),
                s.MODEL_RECORD,
                {
                    "task_version": m["task_version"],
                    "version": 0,
                    "dim": m["dim"],
                    "hidden": m["hidden"],
                    "params": {k: m[k] for k in ("k", "h", "lr_q16", "clip", "baseline_q16")},
                    "weights": list(m["weights"]),
                },
            )
            # ADR 0149 part C: a model on the real-data task (task version 2) whose file declares a dataset hash
            # binds it into the state.
            pins = {pin["table_id"]: pin["hash"] for pin in training.get("real_data", [])}
            if m["task_version"] == 2 and m["table_id"] in pins:
                raw = bytes.fromhex(pins[m["table_id"]])
                if len(raw) == 32:
                    st.put(s.KIND_DATASET, m["table_id"].to_bytes(4, "little"), s.DATASET_RECORD, {"hash": raw})

    zero = bytes(32)
    header = {
        "version": p.PROTOCOL_VERSION,
        "chain_id": chain_id,
        "height": 0,
        "prev_hash": _hex(file["bitcoin_block_hash"], 32),
        "timestamp": file["timestamp"],
        "table_id": 0,
        "table_version": 0,
        "difficulty_bits": file["initial_difficulty_bits"],
        "rarity_bits": 0,
        "flags": 0,
        "tx_root": zero,
        "share_root": zero,
        "state_root": st.root(),
        "miner": bytes(21),
        "trace_digest": zero,
        "nonce": zero,
    }
    genesis_hash = block_hash(header)
    return st, Chain(chain_id=chain_id, genesis_hash=genesis_hash, headers=[header], hashes=[genesis_hash])
