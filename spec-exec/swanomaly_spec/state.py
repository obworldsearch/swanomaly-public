"""Chain state (B.6, ADR 0013): Borsh values under (kind, id) keys, committed by the state root.

A missing key and a default account are the same thing: writing a default account deletes it.
"""

from __future__ import annotations

from typing import Any

from . import consensus as c
from . import hashing as h
from . import params as p
from . import schemas as s
from .borsh import Schema

Key = tuple[int, bytes]

DEV_FUND = h.protocol_account("DEV_FUND")
DEV_FUND_VESTING = h.protocol_account("DEV_FUND_VESTING")


def default_account() -> dict[str, Any]:
    return {"balance": 0, "nonce": 0, "multisig": None, "vesting": None}


class State:
    def __init__(self, entries: dict[Key, bytes] | None = None) -> None:
        self.entries: dict[Key, bytes] = dict(entries or {})

    def copy(self) -> State:
        return State(self.entries)

    def root(self) -> bytes:
        return h.state_root({h.state_key(kind, ident): v for (kind, ident), v in self.entries.items()})

    def get(self, kind: int, ident: bytes, schema: Schema) -> Any:
        raw = self.entries.get((kind, ident))
        return None if raw is None else schema.from_bytes(raw)

    def put(self, kind: int, ident: bytes, schema: Schema, value: Any) -> None:
        self.entries[(kind, ident)] = schema.to_bytes(value)

    def delete(self, kind: int, ident: bytes) -> None:
        self.entries.pop((kind, ident), None)

    # Accounts
    def account(self, address: bytes) -> dict[str, Any]:
        a = self.get(s.KIND_ACCOUNT, address, s.ACCOUNT)
        return default_account() if a is None else dict(a)

    def set_account(self, address: bytes, account: dict[str, Any]) -> None:
        if account == default_account():
            self.delete(s.KIND_ACCOUNT, address)
        else:
            self.put(s.KIND_ACCOUNT, address, s.ACCOUNT, account)

    def credit(self, address: bytes, amount: int) -> None:
        if amount == 0:
            return
        a = self.account(address)
        a["balance"] += amount
        self.set_account(address, a)

    # ADR 0087: maturity, founder vesting, testnet program
    def maturing(self, address: bytes) -> dict[str, Any]:
        m: dict[str, Any] | None = self.get(s.KIND_MATURING, address, s.MATURING)
        return m if m is not None else {"credits": []}

    def credit_maturing(self, address: bytes, amount: int, height: int) -> None:
        """The amount joins the balance and matures after 720 blocks; matured credits drop."""
        if amount == 0:
            return
        self.credit(address, amount)
        pending = [
            dict(x) for x in self.maturing(address)["credits"] if x["height"] + p.REWARD_MATURITY_BLOCKS > height
        ]
        if pending and pending[-1]["height"] == height:
            pending[-1]["amount"] += amount
        else:
            pending.append({"height": height, "amount": amount})
        self.put(s.KIND_MATURING, address, s.MATURING, {"credits": pending})

    def credit_reward(self, address: bytes, amount: int, height: int) -> None:
        """Block rewards and share payouts: maturity, plus the loyalty period of a participant."""
        if amount == 0:
            return
        self.credit_maturing(address, amount, height)
        period = c.loyalty_period(height)
        if period is not None:
            part = self.testnet_participant(address)
            if part is not None and not part["periods"] & (1 << period):
                part["periods"] |= 1 << period
                self.put(s.KIND_TESTNET_PARTICIPANT, address, s.TESTNET_PARTICIPANT, part)

    def testnet_participant(self, address: bytes) -> dict[str, Any] | None:
        v = self.get(s.KIND_TESTNET_PARTICIPANT, address, s.TESTNET_PARTICIPANT)
        return None if v is None else dict(v)

    def tokenomics(self) -> dict[str, Any]:
        t: dict[str, Any] = self.get(s.KIND_TOKENOMICS, b"", s.TOKENOMICS)
        return dict(t)

    def founder_payout(self) -> bytes | None:
        """ADR 0164: the founder's payout address, when the genesis carries one."""
        v = self.get(s.KIND_FOUNDER_PAYOUT, b"", s.FOUNDER_PAYOUT_RECORD)
        return None if v is None else bytes(v["address"])

    def fund_account(self) -> bytes:
        """ADR 0164: the account that receives the Development Fund credits of a block."""
        payout = self.founder_payout()
        return DEV_FUND if payout is None else payout

    def founder_vesting(self) -> dict[str, Any]:
        v = self.get(s.KIND_FOUNDER_VESTING, b"", s.FOUNDER_VESTING)
        return {"window_amount": 0, "weight": 0, "sponsored": 0} if v is None else dict(v)

    def spendable(self, address: bytes, account: dict[str, Any], height: int, sponsor: bool) -> int:
        """Balance minus testnet vesting, the locked loyalty bonus, immature rewards and, for
        DEV_FUND_VESTING outside SponsorTable, the founder coins still vesting."""
        held = c.locked(account["vesting"], height) + c.immature(self.maturing(address), height)
        part = self.testnet_participant(address)
        if part is not None:
            held += c.loyalty_locked(part["bonus"], height)
        if address == DEV_FUND_VESTING and not sponsor:
            held += c.founder_reserved(self.founder_vesting(), self.tokenomics())
        return int(max(0, account["balance"] - held))

    # Registry
    def table(self, table_id: int) -> dict[str, Any] | None:
        t = self.get(s.KIND_TABLE, table_id.to_bytes(4, "little"), s.TABLE_STATE)
        return None if t is None else dict(t)

    def set_table(self, table: dict[str, Any]) -> None:
        self.put(s.KIND_TABLE, table["entry"]["table_id"].to_bytes(4, "little"), s.TABLE_STATE, table)

    def tables(self) -> list[dict[str, Any]]:
        out = [s.TABLE_STATE.from_bytes(v) for (k, _), v in self.entries.items() if k == s.KIND_TABLE]
        return sorted(out, key=lambda t: t["entry"]["table_id"])

    def draw_candidates(self) -> list[tuple[int, int]]:
        return [
            (t["entry"]["table_id"], t["entry"]["base_weight"] + t["sponsored_weight"])
            for t in self.tables()
            if t["status"] == p.TABLE_ACTIVE
        ]

    # Other kinds
    def sponsorship(self, ident: bytes) -> dict[str, Any] | None:
        result: dict[str, Any] | None = self.get(s.KIND_SPONSORSHIP, ident, s.SPONSORSHIP)
        return result

    def anchor(self) -> dict[str, Any]:
        a: dict[str, Any] = self.get(s.KIND_DIFFICULTY_ANCHOR, b"", s.DIFFICULTY_ANCHOR)
        return a

    def totals(self) -> dict[str, Any]:
        t = self.get(s.KIND_CHAIN_TOTALS, b"", s.CHAIN_TOTALS)
        return {"height": 0, "mined_supply": 0, "round_pool": 0} if t is None else dict(t)

    def set_totals(self, totals: dict[str, Any]) -> None:
        self.put(s.KIND_CHAIN_TOTALS, b"", s.CHAIN_TOTALS, totals)

    def schedule(self, height: int) -> list[Any]:
        v = self.get(s.KIND_SCHEDULE, height.to_bytes(8, "little"), s.SCHEDULE)
        return [] if v is None else list(v)

    def push_schedule(self, height: int, change: Any) -> None:
        self.put(s.KIND_SCHEDULE, height.to_bytes(8, "little"), s.SCHEDULE, [*self.schedule(height), change])
