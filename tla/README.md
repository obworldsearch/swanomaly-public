# TLA+ models

Formal models of the consensus: fork choice and the share rounds of public replay (spec §20.4, ADR 0139), model-checked by TLC on
small configurations in CI (`just tla`, which runs `tools/tla-check.sh` in the dev image).

| Model | Configuration | What TLC checks |
| --- | --- | --- |
| `ForkChoice.tla` | `ForkChoice.cfg` | Tips connected and heaviest, work never decreases, no switch deeper than the guard without operator confirmation, agreement on tip work once the network is quiet (§6.9) |
| `ForkChoice.tla` | `ForkChoiceGuardReachable.cfg` | Expected violation: the reorganisation guard is really exercised |
| `PublicReplay.tla` | `PublicReplay.cfg` | A block pays exactly a strictly sorted list of at most `Cap` valid shares of the round it closes, whatever the proposer submits (forged shares, shares of other rounds, duplicates, lists over the cap, any share at the genesis block); an honest builder's body (the lowest tickets, sorted) is always accepted; every unit of the round pool is conserved: emitted = paid + still in the pool, and a round with no paid share carries its whole pool into the next one, nothing goes to the Development Fund (ADR 0140 amended) |
| `PublicReplay.tla` | `PublicReplayNoRoundCheck.cfg` | Expected violation: without the round check, a share of another round is paid |
| `PublicReplay.tla` | `PublicReplayNoUniqueCheck.cfg` | Expected violation: without the sorted-unique check, a share is paid twice |
| `PublicReplay.tla` | `PublicReplayNoCapCheck.cfg` | Expected violation: without the cap, more than `Cap` shares are paid |

The committee models (`Committee*.tla`) are gone with the committee (ADR 0139). `PublicReplay.tla` models what the rule accepts and pays; that a node
really replays every share with the right engine is a property of the code and the golden vectors, not of this model.

Choices and measured state counts are in ADR 0016.
