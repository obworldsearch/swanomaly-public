# spec-exec — executable specification of the state transition

Public-replay design (ADR 0139, ADR 0140): no committee, envelope or certificate.

A second, independent implementation of the Swanomaly state transition in Python (spec §21.4). It
reads a genesis file and block bytes, and computes either the new state root or the reason the
block is invalid, following §6 and Appendices A and B, and the choices recorded in ADRs 0005,
0006, 0007, 0010 and 0013. The node and this specification must agree on every block
(ADR 0015).

| Module | Content |
| --- | --- |
| `params.py` | Appendix A values used by the transition |
| `borsh.py`, `schemas.py` | Borsh and the Appendix B schemas, written as data |
| `hashing.py` | Tagged BLAKE3, Merkle trees, the state root, addresses |
| `bech32.py` | Bech32m addresses |
| `crypto.py` | Strict Ed25519 (from RFC 8032), the ML-DSA-65 oracle (`mldsa.py`) |
| `replay.py` | The replay oracle of an attempt (ADR 0139) and the stand-in engine of the differential corpus |
| `consensus.py` | Difficulty, draw, lottery, emission, rewards, vesting, sponsorship, registry entries, time |
| `state.py` | State entries and the canonical-absence rule |
| `execution.py` | Transaction checks and effects |
| `transition.py` | The block transition and the validity checks of §6.10 in the order of ADR 0139 (ticket, replay of the winning attempt, shares replayed one by one, state root) |
| `genesis.py` | Genesis from the node's JSON genesis file |
| `train_real.py` | The real-data training step (ADR 0146): `RDS1` files, the pinned hashes, the draw of a record, the step. Checked bit for bit against `golden/real-v1.txt` and `golden/real-v1-net8.txt` of `swanomaly-mined-train` (`SWANOMALY_REAL_DATA_DIR=<dir with the .rds files> uv run --frozen pytest tests/test_training_real.py`; the tests on real files are skipped without it) |

## Commands (inside the dev image)

```bash
tools/dev.sh just test-py        # unit tests
tools/dev.sh just lint-py        # ruff format, ruff check, mypy --strict
tools/dev.sh just spec-diff      # 10 random sequences of 150 blocks from the node, replayed here
```

The 12 table simulators are not re-implemented here: the replay is an oracle (`replay.Replay`). The
differential corpus is built with a stand-in engine defined identically in
`crates/swanomaly-node/src/bin/spec-vectors.rs` and `replay.stand_in` (digest = `H(trace, seed)`, block
threshold met when `seed[0] >= 16`, share threshold when `seed[0] >= 8`); the corpus names it and the
differential test refuses any other.
