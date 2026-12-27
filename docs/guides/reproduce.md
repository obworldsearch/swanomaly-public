# Reproducing results

## A block

Run a node: it replays every winning attempt and paid share. To check one table by hand, `swanomaly-miner self-test --engine <library> --golden tables/<code>/v<n>/golden/v<n>.json`.

## The chain

A node synced from genesis recomputes every state root, including every training step. Two nodes on the same chain must show the same model weights (`get_model`).

## A model file

Builders of the data files are in `tools/real-data/` (source addresses and filters are in the scripts). The builders of the SPA-06, SWX-04 and SPA-10 files are in `tools/real-data/solution_a/`; the SPA-10 builder also needs light-curve records that are not in this repository. Rebuild a file and compare its BLAKE3 hash with the one pinned in `crates/swanomaly-mined-train/src/real.rs`. A source that was revised since will give another file: the pinned file is the reference.

## The training

`crates/swanomaly-mined-train/golden/real-v1.txt` holds expected results for the seven mined-table tasks; `spec-exec/swanomaly_spec/train_real.py` recomputes them in Python.

```sh
cargo test --release -p swanomaly-mined-train
```
