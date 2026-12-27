"""Amounts are whole numbers of cygnets (1 SWNM = 100,000,000 cygnets). No floating point anywhere."""

from __future__ import annotations

import re

CYGNETS_PER_SWNM = 100_000_000
_AMOUNT = re.compile(r"([0-9]+)(?:\.([0-9]{1,8}))?")


def to_cygnets(swnm: str) -> int:
    """`"1.5"` to 150000000. Text only: a float would already have lost the exact value."""
    if not isinstance(swnm, str):
        raise TypeError("give the amount as text, for example \"1.5\"")
    match = _AMOUNT.fullmatch(swnm)
    if match is None:
        raise ValueError(f"not an amount in SWNM with at most 8 decimals: {swnm!r}")
    whole, fraction = match.groups()
    return int(whole) * CYGNETS_PER_SWNM + int((fraction or "").ljust(8, "0"))


def format_swnm(cygnets: int) -> str:
    """150000000 to `"1.50000000"`."""
    if cygnets < 0:
        raise ValueError("an amount is not negative")
    return f"{cygnets // CYGNETS_PER_SWNM}.{cygnets % CYGNETS_PER_SWNM:08d}"
