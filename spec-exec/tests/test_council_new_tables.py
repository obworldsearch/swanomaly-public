"""No transaction adds a table or a table version (ADR 0174)."""

import pytest
from council_harness import DELAY, Chain, entry, run_random

from swanomaly_spec.execution import TxError


def entries_of_the_genesis(chain: Chain) -> None:
    tables = chain.st.tables()
    assert [t["entry"]["table_id"] for t in tables] == chain.ids, "no table enters after the genesis"
    for t in tables:
        now = t["entry"]
        assert now == entry(now["table_id"], now["base_weight"]), "only the weight changes"


def test_no_transaction_adds_a_table_or_a_version() -> None:
    chain = Chain([100, 60], entries_of_the_genesis)
    at = 1 + DELAY
    for action in (
        ("Add", dict(entry(1099, 100), activation_height=at)),
        ("Upgrade", dict(entry(chain.ids[0], 100), version=2, activation_height=at)),
    ):
        with pytest.raises(TxError, match="invalid_registry_action"):
            chain.send(action, at)


@pytest.mark.parametrize("seed", range(150))
def test_no_sequence_of_council_transactions_changes_an_entry(seed: int) -> None:
    run_random(seed, entries_of_the_genesis)
