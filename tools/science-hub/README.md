# Science hub: CPU and GPU miners contribute to scientific training, off consensus

A miner who **chooses** to start the worker trains candidate models of real-data tasks. A hub without a GPU checks the work and keeps a
replayable ledger. Nothing here is paid, and no block, reward or node depends on it.

## What a miner computes

A **unit** is a set of candidate models. Candidate `j` follows from public values only (data hash, current champion, miner, unit number,
`j`): learning rate, clip, start, shape, and the records of its 2,048 steps of 16 records. The miner cannot pick easy ones.

| Hardware | Candidates per unit |
|---|---|
| CPU | 8 per thread, at most 64 |
| NVIDIA GPU | 8,192 |

A candidate is the same integer calculation on every machine (`intnet.rs` of the chain), so **a CPU checks a GPU result bit for bit**.
No CPU is turned away and no GPU is needed to verify.

## Coverage units (Discovery Engine)

A second kind of unit needs no GPU and no training: **injection draws**. Draw `k` is a synthetic transit, fixed by the set of light
curves and `k` alone, injected into a real TESS curve and searched with the Discovery Engine's own code
(`sdisc.dist.injections`, branch `ai-distributed` of that repository). Many draws give the map of what the search can and cannot
find, by depth and period, with narrower intervals as participants are added. It measures the search; it discovers nothing.

A worker offers it with `--sdisc <src of the engine> --curves <its data folder>`, in the engine's environment (same code and
libraries, or the hub does not hand it the unit). The hub checks that every record follows its draw, recomputes a tenth of them (at
least 2) chosen after reception, and hands out again the draws of a unit that never returns. The engine reads the export back with
`sdisc.dist.injections.read_export`.

## What the hub checks

1. the score of the submitted model, recomputed;
2. `1 + candidates/256` candidates drawn after the miner committed to all of them (Merkle root), recomputed;
3. the winner, recomputed before it replaces the champion (gain above 1/1,024 on the selection records).

A miner who did not compute a fraction `f` of his unit escapes with probability about `(1-f)^k`, `k` the audited candidates (1 on a CPU
unit, 33 on a GPU unit). That protects the contribution **record**; the model is protected by check 3, which always runs. A new identity
costs nothing: two strikes ban an identity, not a person.

## Commands

Build once (containers already used by the project; no download):

```
# CPU checker and CPU miner (the chain's own network), Linux
tools/dev.sh sh -c 'cargo build --release --locked -p swanomaly-mined-train --example science_unit \
  && cp /target/release/examples/science_unit tools/science-hub/out/science_unit-linux'
# Windows: same with --target x86_64-pc-windows-gnu in the cross-build image, copy science_unit.exe
# GPU kernel
docker run --rm -v "$PWD/tools/science-hub:/w" -w /w nvidia/cuda:13.0.1-devel-ubuntu22.04 nvcc -O3 -std=c++17 -fatbin \
  kernel_science.cu -o out/science.fatbin -gencode arch=compute_75,code=sm_75 -gencode arch=compute_86,code=sm_86 \
  -gencode arch=compute_89,code=sm_89 -gencode arch=compute_90,code=sm_90 -gencode arch=compute_120,code=sm_120 \
  -gencode arch=compute_120,code=compute_120
```

Then, with Python 3.12 (standard library only; the GPU is reached through the driver already installed):

```
python -I tools/science-hub/datasets.py <dir of the .rds files> data --swx <SWX-01 dir>
python -I tools/science-hub/net.py hub data ledger.jsonl --round 120
python -I tools/science-hub/net.py worker data --opt-in --device auto --units 10
python -I tools/science-hub/export.py ledger.jsonl data science.json
python -I tools/science-hub/test_science.py data
```

The hub listens on `127.0.0.1` only. Workers on other machines need a TLS reverse proxy in front of it; none has been deployed or tried.
Each worker prepares the data itself from public sources; a unit names the hash of the records it is for.

## Protocol additions for a miner application

`--cert` and `--key` make the hub speak TLS (`worker --ca` for a private certificate).

| Request | Content |
|---|---|
| `POST /register` | `hardware.have`: SHA-256 of the records files the worker holds; `hardware.max_candidates` (1 to 8,192): unit never larger |
| `POST /task`, `GET /status` | also `domain` and `use` (a plain sentence); `/task` also `bytes`, the size of the records file |
| `GET /data/<sha256>` | the records file, only where the sources allow redistribution (1003, 9001, 23012, storm) |
| `POST /history` (signed) | `units`, `accepted`, `refused` (stale ones included), `champions`, and per task with `gain_ppm` |

`gain_ppm` is the error taken off by the models this identity moved, in millionths of the task's baseline, on the selection records:
not yet a gain on new data.

## Running it as a service

`net.py hub <data> --state <dir>` keeps the ledger (`ledger.jsonl`) and the workers and counts (`state.db`, which holds the
workers' keys) and continues them after a restart. Moving the service is copying that folder.

| Route (GET, no signature, cached 5 s) | Content |
|---|---|
| `/health` | `running` or `suspended` and why, round, tasks, uptime |
| `/v1/public/stats` | `swanomaly.science.stats/1`: units issued, returned, validated, rejected, stale; workers; per task; last 20 |
| `/v1/public/workers/<public id>` | `swanomaly.science.worker/1`: the same for one worker; 404 if unknown |

A public id is derived from the identity; no key, request identity or address appears in a public answer. Limits
(`--node-rpc`, `--max-tip-age`, `--max-load`, `--min-free-gb`, `--max-state-gb`, `--max-gb-day`) suspend the hub (503 on work and
data) and it resumes after three good checks; the round clock waits, so nobody is blamed. Processor and memory limits are the
service manager's (systemd `CPUQuota`, `MemoryMax`).

Capacity, measured in a container of 1 core and 1.5 GB on 25 December (real workers on one machine, processor time of the hub for
one worker's register, work, submission and check):

| Unit | 9001 | 1003 | 23012 | storm |
|---|---|---|---|---|
| Processor worker (8 candidates) | 28 ms | 31 ms | 47 ms | 57 ms |
| Graphics-card worker (8,192 candidates) | 385 ms | not measured | 670 ms | 1.5 s |

Memory stayed under 110 MB. A worker gets one unit a round, so with `--round 600` one core serves in theory about 10,000 processor
workers (28 to 57 ms each) or 390 to 1,500 graphics-card workers; plan on half.

**A unit is not lost when its round ends.** It stays good for 30 minutes, until its champion moves (then it is counted stale, with no
strike); a challenge waits two minutes. Measured on an RTX 5070 Ti Laptop: a unit of 8,192 candidates takes 14.3 s on storm (41
inputs), 1.2 to 1.6 s on 9001, 1003 and 23012, plus 2.8 s for a cold driver and module; with rounds of 8 s both storm units were
accepted. A card whose unit took more than 2 minutes gets half as many candidates next time (never below 512). With `--round 600`
a card ten times slower than this one still returns in time (about 2.5 minutes on storm, not measured on such a card).

**The ledger is archived by the hub itself.** Between rounds, past `--segment-mb` (64), the ledger is compressed into
`<state>/archive/ledger-<first event>-<last event>.jsonl.gz`, read back, and a new ledger starts with a checkpoint that continues
the chain; a restart reads only the current ledger. Measured: 578 bytes a unit in the ledger, 186 archived, 2.3 s to archive 58 MB.
So 10 GB holds about 50 million units (2,000 workers with `--round 600`: about 180 days). `/health` lists `warnings`
(`state_80_percent`, `disk_low_soon`, `archive_failed`) before anything stops, and the hub logs them as `ALERT:`; at the limit it
suspends (`state_full`), it never deletes.

With `--archive-to <mounted folder>` each segment is also copied there, and local copies are removed, oldest first, only when the
archive passes half of `--max-state-gb` and only after the copy has the same SHA-256 (noted in `archive/moved.log`). To check or
restore: `python -I net.py verify <state> [--archive <folder of moved segments>]` recomputes the chain from event 0 and names a
missing or altered segment; to restore, copy the segments back into `<state>/archive/`. A backup of the state folder is
`state.db` (database backup), `ledger.jsonl` and `archive/`, in that order.

## Export `swanomaly-science/1` (Discovery Engine, interfaces)

Built from the ledger alone, after its chain is verified and every champion recomputed.

| Field | Content |
|---|---|
| `schema`, `ledger_head`, `events`, `champions_recomputed` | what was read and re-checked |
| `participants` | `kind`: `simulated` (a benchmark) or `unverified` (identities of an open hub, not proven to be distinct machines); `identities` |
| `tasks.<name>` | `inputs`, `data_sha256`, `source_pin`, `records` (counts), `units`, `candidates` |
| `tasks.<name>.model` | `version`, `hidden`, `weights` (Q16 integers), `id`, `selection_skill`, `test_skill`; `null` if nothing beat the start |
| `tasks.<name>.history[]` | one point per champion: `version`, `ledger_seq`, `miner`, `candidates_so_far`, `selection_skill`, `test_skill` |
| `miners.<id>` | `units`, `refused`, `candidates`, `champion_moves` |
| `notes` | the limits that must be shown next to any figure |

Tasks: `1003` rain, `1004` cyclones, `8006` and `8010` TESS vetting, `9001` geomagnetic activity, `9004` Kepler vetting, `15001`
exchange rates, `23012` dimuons, `storm` (Kp >= 5 within 24 h, 41 inputs of solar-wind history). Model formula: `intnet.rs`.

## Limits

- Selection and test records are public: a miner could tune a model to the selection records; the test records show it only if he
  did not tune to them too. A score measured on observations published **after** a model was sent is the only strong check, and
  this hub does not do it yet.
- Contribution counts are not proof of distinct people or machines.
- The GPU kernel covers these small integer networks (64 inputs, 32 hidden units). Deep networks (images, light curves) need a
  framework that is not installed (download to be approved).
- The miner application does not start the worker; it is a separate program.
