"""Transaction validity and execution (§6.3, §6.13 to §6.16, ADR 0013, ADR 0049).

Checks run in a fixed order and a transaction raises :class:`TxError` before its first write.
Error codes are the snake-case names of the node's `TxError` variants.
"""

from __future__ import annotations

import itertools
from typing import Any

from . import consensus as c
from . import crypto
from . import hashing as h
from . import params as p
from . import schemas as s
from .state import State

DEV_FUND = h.protocol_account("DEV_FUND")
DEV_FUND_VESTING = h.protocol_account("DEV_FUND_VESTING")
SPONSORSHIP_POOL = h.protocol_account("SPONSORSHIP_POOL")
BURN = h.protocol_account("BURN")
TABLE_COUNCIL = h.protocol_account("TABLE_COUNCIL")
FOUNDER_ACCOUNTS = (TABLE_COUNCIL, DEV_FUND, DEV_FUND_VESTING)


class TxError(Exception):
    def __init__(self, code: str) -> None:
        super().__init__(code)
        self.code = code


def tx_id(tx: dict[str, Any]) -> bytes:
    """tx_id = signing message = H("swanomaly/v1/tx", borsh(Transaction)) (B.4)."""
    return h.tagged_hash(h.TX, s.TRANSACTION.to_bytes(tx))


def _ed25519_half(key: tuple[str, Any]) -> bytes:
    """The Ed25519 public key of an ``AuthKey`` (the whole key for Ed25519, one half for a hybrid)."""
    scheme, payload = key
    half: bytes = payload if scheme == "Ed25519" else payload["ed25519"]
    return half


def _signature_ok(key: tuple[str, Any], ident: bytes, sig: tuple[str, Any]) -> bool:
    """Scheme of the signature equals scheme of the key; a hybrid needs both halves (ADR 0134)."""
    (k_scheme, k), (s_scheme, s) = key, sig
    if k_scheme != s_scheme:
        return False
    if k_scheme == "Ed25519":
        return crypto.ed25519_verify_strict(k, ident, s)
    return crypto.ed25519_verify_strict(k["ed25519"], ident, s["ed25519"]) and crypto.ML_DSA.verify(
        k["ml_dsa_65"], ident, crypto.TX_ML_DSA_65_CONTEXT, s["ml_dsa_65"]
    )


def policy_ok(policy: dict[str, Any]) -> bool:
    keys, t, req = policy["keys"], policy["threshold"], list(policy["required"])
    return (
        1 <= len(keys) <= p.MULTISIG_MAX_KEYS
        and 1 <= t <= len(keys)
        and len({s.AUTH_KEY.to_bytes(k) for k in keys}) == len(keys)  # a hybrid key holds a dict: compare encodings
        and all(a < b for a, b in itertools.pairwise(req))
        and all(r < len(keys) for r in req)
        and len(req) <= t
        and all(crypto.ed25519_public_key_ok(_ed25519_half(k)) for k in keys)
    )


def check_stateless(stx: dict[str, Any], chain_id: int) -> bytes:
    tx, sigs = stx["tx"], stx["signatures"]
    if tx["chain_id"] != chain_id:
        raise TxError("wrong_chain")
    if tx["fee"] < c.minimum_fee(len(s.SIGNED_TRANSACTION.to_bytes(stx))):
        raise TxError("fee_too_low")
    if not 1 <= len(sigs) <= p.MULTISIG_MAX_KEYS:
        raise TxError("unauthorised")
    if any(a["key_index"] >= b["key_index"] for a, b in itertools.pairwise(sigs)):
        raise TxError("unauthorised")
    ident = tx_id(tx)
    for sig in sigs:
        if not _signature_ok(sig["key"], ident, sig["signature"]):
            raise TxError("invalid_signature")
    kind, body = tx["kind"]
    if kind == "Transfer" and len(body["memo"]) > p.MEMO_MAX:
        raise TxError("memo_too_long")
    if kind in ("MultisigCreate", "MultisigUpdate") and not policy_ok(body["policy"]):
        raise TxError("invalid_policy")
    if kind == "MultisigRotate":
        _check_proofs(tx, body)
    return ident


def key_rotation_message(chain_id: int, sender: bytes, nonce: int, policy: dict[str, Any]) -> bytes:
    """What each new key of a replacement signs (ADR 0176)."""
    data = s.KEY_ROTATION.to_bytes({"chain_id": chain_id, "sender": sender, "nonce": nonce, "policy": policy})
    return h.tagged_hash(h.KEY_ROTATION, data)


def _check_proofs(tx: dict[str, Any], body: dict[str, Any]) -> None:
    """One valid signature per key of the new policy, in key order."""
    policy, proofs = body["policy"], body["proofs"]
    if not policy_ok(policy) or len(proofs) != len(policy["keys"]):
        raise TxError("invalid_policy")
    message = key_rotation_message(tx["chain_id"], tx["sender"], tx["nonce"], policy)
    if not all(_signature_ok(key, message, proof) for key, proof in zip(policy["keys"], proofs, strict=True)):
        raise TxError("invalid_signature")


def founder_policy_floor(policy: dict[str, Any]) -> bool:
    """The floor of a founder policy (ADR 0176): threshold 2 or more, a spare key, no required key, and no key half used
    twice."""
    keys = policy["keys"]
    ed_halves = [_ed25519_half(k) for k in keys]
    ml_halves = [bytes(body["ml_dsa_65"]) for scheme, body in keys if scheme == "Hybrid"]
    return (
        policy["threshold"] >= 2
        and len(keys) > policy["threshold"]
        and not list(policy["required"])
        and len(set(ed_halves)) == len(ed_halves)
        and len(set(ml_halves)) == len(ml_halves)
    )


def rotation_allowed(current: dict[str, Any], new: dict[str, Any]) -> bool:
    """The floor, and an account that holds only hybrid keys never goes back to a key without the post-quantum half."""

    def hybrid(policy: dict[str, Any]) -> bool:
        return all(scheme == "Hybrid" for scheme, _ in policy["keys"])

    return founder_policy_floor(new) and (hybrid(new) or not hybrid(current))


def _satisfies(policy: dict[str, Any], sigs: list[dict[str, Any]]) -> bool:
    keys = policy["keys"]
    signed = {sig["key_index"] for sig in sigs}
    return (
        all(sig["key_index"] < len(keys) and keys[sig["key_index"]] == sig["key"] for sig in sigs)
        and len(sigs) >= policy["threshold"]
        and all(r in signed for r in policy["required"])
    )


def _authorise(sender: bytes, policy: dict[str, Any] | None, kind: str, body: Any, sigs: list[dict[str, Any]]) -> None:
    if kind == "MultisigCreate" and policy is None:
        ok = _satisfies(body["policy"], sigs) and any(h.address_from_key(x["key"]) == sender for x in sigs)
    elif (kind == "MultisigCreate" and policy is not None) or (kind == "MultisigUpdate" and policy is None):
        raise TxError("invalid_policy")
    elif policy is not None:
        ok = _satisfies(policy, sigs)
    else:
        ok = len(sigs) == 1 and sigs[0]["key_index"] == 0 and h.address_from_key(sigs[0]["key"]) == sender
    if not ok:
        raise TxError("unauthorised")


def _check_sender(sender: bytes, kind: str) -> None:
    founder = sender in FOUNDER_ACCOUNTS
    if (kind == "RegistryUpdate" and sender != TABLE_COUNCIL) or (kind == "MultisigRotate" and not founder):
        raise TxError("wrong_sender")
    # A founder policy is replaced only with proof that the new keys sign (ADR 0176).
    if kind == "MultisigUpdate" and founder:
        raise TxError("invalid_policy")


def apply(state: State, chain_id: int, height: int, stx: dict[str, Any]) -> int:
    """Validates and applies one transaction; returns its fee."""
    ident = check_stateless(stx, chain_id)
    tx = stx["tx"]
    kind, body = tx["kind"]
    account = state.account(tx["sender"])
    if tx["nonce"] != account["nonce"]:
        raise TxError("bad_nonce")
    _check_sender(tx["sender"], kind)
    _authorise(tx["sender"], account["multisig"], kind, body, stx["signatures"])
    amount = body["amount"] if kind in ("Transfer", "SponsorTable") else 0
    spend = tx["fee"] + amount
    if spend >= 2**64:
        raise TxError("overflow")
    # ADR 0087: vesting founder coins may be spent only in SponsorTable.
    sponsor = kind == "SponsorTable"
    if spend > state.spendable(tx["sender"], account, height, sponsor):
        raise TxError("insufficient_funds")

    if kind == "MultisigRotate" and not (account["multisig"] and rotation_allowed(account["multisig"], body["policy"])):
        raise TxError("invalid_policy")
    effects = _plan(state, height, ident, kind, body)
    if sponsor and tx["sender"] == DEV_FUND_VESTING:
        fv = state.founder_vesting()
        fv["sponsored"] += spend
        state.put(s.KIND_FOUNDER_VESTING, b"", s.FOUNDER_VESTING, fv)

    account["balance"] -= spend
    account["nonce"] += 1
    if kind in ("MultisigCreate", "MultisigUpdate", "MultisigRotate"):
        account["multisig"] = body["policy"]
    state.set_account(tx["sender"], account)
    for effect in effects:
        effect(state)
    return int(tx["fee"])


Effect = Any  # Callable[[State], None]


def _plan(state: State, height: int, ident: bytes, kind: str, body: Any) -> list[Effect]:
    if kind == "Transfer":
        return [lambda st: st.credit(body["to"], body["amount"])]
    if kind in ("MultisigCreate", "MultisigUpdate", "MultisigRotate"):
        return []
    if kind == "SponsorTable":
        return _plan_sponsor(state, height, ident, body)
    if kind == "RegistryUpdate":
        return _plan_registry(state, height, body["action"])
    raise TxError("unknown_kind")


def _plan_sponsor(state: State, height: int, ident: bytes, body: Any) -> list[Effect]:
    table = state.table(body["table_id"])
    if table is None or table["status"] != p.TABLE_ACTIVE:
        raise TxError("unknown_table")
    if table["entry"]["base_weight"] == 0:
        raise TxError("training_only_table")
    active = [t for t in state.tables() if t["status"] == p.TABLE_ACTIVE]
    total = sum(t["entry"]["base_weight"] + t["sponsored_weight"] for t in active)
    all_sponsored = sum(t["sponsored_weight"] for t in active)
    outcome = c.sponsor(
        body["amount"], body["duration_blocks"], table["entry"]["base_weight"], table["sponsored_weight"],
        all_sponsored, total,
    )  # fmt: skip
    if isinstance(outcome, str):
        raise TxError(f"consensus:{outcome}")
    added, burned, to_pool = outcome
    table["sponsored_weight"] += added
    start = height + 1
    sponsorship = {
        "id": ident,
        "table_id": body["table_id"],
        "weight": added,
        "start_height": start,
        "end_height": start + body["duration_blocks"],
        "pool_remaining": to_pool,
    }

    def write(st: State) -> None:
        st.credit(BURN, burned)
        st.credit(SPONSORSHIP_POOL, to_pool)
        st.set_table(table)
        st.push_schedule(sponsorship["end_height"], ("SponsorshipEnd", {"id": ident}))
        st.put(s.KIND_SPONSORSHIP, ident, s.SPONSORSHIP, sponsorship)

    return [write]


def _another_table_can_be_drawn(state: State, table_id: int) -> bool:
    """With no drawable table no block can be made again, so the last one is never deprecated (ADR 0174)."""
    return any(
        t["entry"]["table_id"] != table_id and t["status"] == p.TABLE_ACTIVE and t["entry"]["base_weight"] > 0
        for t in state.tables()
    )


def _plan_registry(state: State, height: int, action: Any) -> list[Effect]:
    name, a = action
    delayed = height + p.REGISTRY_ACTIVATION_DELAY
    # An Upgrade carries a base weight too: it would give a training-only table the draw weight a Reweight is refused.
    if name == "Upgrade" and a["base_weight"] > 0:
        upgraded = state.table(a["table_id"])
        if upgraded is not None and upgraded["entry"]["base_weight"] == 0:
            raise TxError("training_only_table")

    def live(table_id: int) -> dict[str, Any]:
        t = state.table(table_id)
        if t is None or t["status"] == p.TABLE_RETIRED:
            raise TxError("unknown_table")
        return t

    def schedule(at: int) -> list[Effect]:
        def write(st: State) -> None:
            st.push_schedule(at, ("Registry", action))

        return [write]

    # A table or a version needs node software consensus cannot see: neither arrives by a transaction (ADR 0174).
    if name in ("Add", "Upgrade"):
        raise TxError("invalid_registry_action")
    if name == "Reweight":
        current = live(a["table_id"])
        if a["base_weight"] == 0:
            raise TxError("invalid_registry_action")
        # A table of weight 0 is training only (ADR 0127): drawn, it stops the chain.
        if current["entry"]["base_weight"] == 0:
            raise TxError("training_only_table")
        if a["activation_height"] < delayed:
            raise TxError("activation_too_early")
        return schedule(a["activation_height"])
    if name == "Deprecate":
        current = live(a["table_id"])
        if current["status"] not in (p.TABLE_ACTIVE, p.TABLE_SCHEDULED):
            raise TxError("invalid_registry_action")
        if not _another_table_can_be_drawn(state, a["table_id"]):
            raise TxError("invalid_registry_action")
        if a["emergency"]:
            current["status"] = p.TABLE_DEPRECATED
            return [lambda st: st.set_table(current)]
        return schedule(delayed)
    # Retire
    current = live(a["table_id"])
    if current["status"] != p.TABLE_DEPRECATED:
        raise TxError("invalid_registry_action")
    current["status"] = p.TABLE_RETIRED
    return [lambda st: st.set_table(current)]


def apply_scheduled_registry(state: State, action: Any) -> None:
    """A delayed registry change at the end of block A - 1; overtaken changes are skipped."""
    name, a = action
    table = state.table(a["table_id"])
    if table is None or table["status"] == p.TABLE_RETIRED:
        return
    if name == "Add" and table["status"] == p.TABLE_SCHEDULED:
        table["status"] = p.TABLE_ACTIVE
    elif name == "Upgrade" and a["version"] > table["entry"]["version"]:
        table["entry"] = a
        table["c_t"] = 0
        table["u_t"] = 0
    elif name == "Reweight":
        table["entry"]["base_weight"] = a["base_weight"]
    elif (
        name == "Deprecate"
        and table["status"] in (p.TABLE_ACTIVE, p.TABLE_SCHEDULED)
        and _another_table_can_be_drawn(state, a["table_id"])
    ):
        table["status"] = p.TABLE_DEPRECATED
    else:
        return
    state.set_table(table)


def _release_to_round_pool(state: State, amount: int) -> None:
    if amount == 0:
        return
    pool = state.account(SPONSORSHIP_POOL)
    if pool["balance"] < amount:
        raise ValueError("sponsorship pool below its campaigns")
    pool["balance"] -= amount
    state.set_account(SPONSORSHIP_POOL, pool)
    totals = state.totals()
    totals["round_pool"] += amount
    state.set_totals(totals)


def release_sponsorships(state: State, table_id: int, height: int) -> None:
    """Sponsorship release (§6.15, ADR 0017): each campaign of the drawn table whose window holds
    the block releases pool - floor(pool x (end - 1 - h) / (end - h)) into the round pool."""
    campaigns = sorted(
        (ident, s.SPONSORSHIP.from_bytes(v)) for (kind, ident), v in state.entries.items() if kind == s.KIND_SPONSORSHIP
    )
    for ident, sp in campaigns:
        if (
            sp["table_id"] != table_id
            or not sp["start_height"] <= height < sp["end_height"]
            or sp["pool_remaining"] == 0
        ):
            continue
        remaining = sp["end_height"] - height
        release = sp["pool_remaining"] - sp["pool_remaining"] * (remaining - 1) // remaining
        sp["pool_remaining"] -= release
        state.put(s.KIND_SPONSORSHIP, ident, s.SPONSORSHIP, sp)
        _release_to_round_pool(state, release)


def end_sponsorship(state: State, ident: bytes) -> None:
    """End of a campaign: its weight leaves the table, unreleased funds go to the current block's
    round pool, and the record is removed (ADR 0017)."""
    sp = state.sponsorship(ident)
    if sp is None:
        return
    table = state.table(sp["table_id"])
    if table is not None:
        table["sponsored_weight"] = max(0, table["sponsored_weight"] - sp["weight"])
        state.set_table(table)
    _release_to_round_pool(state, sp["pool_remaining"])
    state.delete(s.KIND_SPONSORSHIP, ident)
