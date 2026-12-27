"""The last drawable table stays (ADR 0174), delayed and simultaneous deprecations included."""

import pytest
from council_harness import DELAY, Chain, deprecate, run_random

from swanomaly_spec.execution import TxError


def one_table_is_drawn(chain: Chain) -> None:
    assert chain.drawable(), "no drawable table: the chain is stopped"


def test_the_last_drawable_table_is_never_deprecated() -> None:
    chain = Chain([100, 100, 0], one_table_is_drawn)
    a, b, training = chain.ids
    chain.send(deprecate(a, True))
    for emergency in (True, False):
        with pytest.raises(TxError, match="invalid_registry_action"):
            chain.send(deprecate(b, emergency), 1 + DELAY)
    chain.send(deprecate(training, True))
    assert chain.drawable() == [b]


def test_delayed_deprecations_of_every_table_keep_one() -> None:
    chain = Chain([100, 60, 25], one_table_is_drawn)
    for table_id in chain.ids:
        chain.send(deprecate(table_id, False), 1 + DELAY)
    chain.advance(1 + DELAY)
    assert chain.drawable() == [chain.ids[2]]


@pytest.mark.parametrize("seed", range(150))
def test_no_sequence_of_council_transactions_empties_the_draw(seed: int) -> None:
    run_random(seed, one_table_is_drawn)
