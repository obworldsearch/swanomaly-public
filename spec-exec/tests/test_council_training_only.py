"""A table of weight 0 is never given a draw weight (ADR 0174): it has no attempt to play."""

import pytest
from council_harness import DELAY, Chain, entry, reweight, run_random

from swanomaly_spec.execution import TxError


def weight_zero_stays(chain: Chain) -> None:
    for table in chain.st.tables():
        table_id = table["entry"]["table_id"]
        if chain.weights.get(table_id) == 0:
            assert table["entry"]["base_weight"] == 0, "a table of weight 0 was given a draw weight"


def test_a_table_of_weight_zero_is_never_given_a_weight() -> None:
    chain = Chain([100, 0], weight_zero_stays)
    _, training = chain.ids
    at = 1 + DELAY
    for action in (
        reweight(training, 80, at),
        ("Upgrade", dict(entry(training, 80), version=2, activation_height=at)),
    ):
        with pytest.raises(TxError, match="training_only_table"):
            chain.send(action, at)


@pytest.mark.parametrize("seed", range(150))
def test_no_sequence_of_council_transactions_weighs_a_training_only_table(seed: int) -> None:
    run_random(seed, weight_zero_stays)
