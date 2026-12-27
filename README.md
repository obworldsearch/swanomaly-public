# Swanomaly

Swanomaly is a proof-of-work chain whose mining work is running scientific simulations of rare events: every
winning attempt is public and can be replayed by anyone. Coin: SWNM, 20,000,000 maximum.

| | |
| --- | --- |
| Website and downloads | https://swanomaly.org |
| Block explorer | https://explorer.swanomaly.org |
| Wallet | https://wallet.swanomaly.org |
| Public API | https://api.swanomaly.org/v1/status |

## What this repository contains

- `crates/`: the node, the miner, the consensus rules, the state and genesis, the networking, the wallet core, the public API and the indexer.
- `tables/`: the simulators of the mining tables (the seven tables of the mainnet launch set, and ATM-11, the reference table of the miner and the tests), their engines (CPU and CUDA sources) and their golden test vectors.
- `packages/`, `apps/`: the TypeScript SDK and wallet libraries, and the desktop, mobile, web, explorer and wallet applications.
- `spec-exec/`, `tla/`, `ml/`: the executable specification checks, the TLA+ models and the analysis code.

Design documents and operations material are not part of this repository.

## Status

The mainnet opens on 27 December 2026; its first block can be produced from 11:00 UTC. Programs, the genesis file, the first peers, the data files of the models, `SHA256SUMS` and its signature are on https://swanomaly.org/download.

### Mine

Download the miner for your system, check it against `SHA256SUMS`, then:

```
swanomaly-miner --payout <your swnm1 address> --gpu
```

Leave out `--gpu` to mine with the processor only. With your own node (builds that include it): `swanomaly-miner --local-node --payout <address> --gpu`. For a pool: `--pool <pool address> --node <pool endpoint>`, and `--payout` is your worker address. The signed table packages are fetched from https://swanomaly.org/packages and checked before they are loaded.

## The mainnet launch set

The mainnet draws one of seven tables for each block, at equal weight: ATM-03 (extreme rainfall), ATM-04 (tropical cyclone intensity), SWX-01 (geomagnetic superstorm),
SWX-04 (ionospheric blackout), SPA-06 (superflare), FIN-01 (market crash) and PHY-12 (dimuon bump search). The public testnet, now closed, ran a wider set of twelve tables.

The chain has seven mined tables and eight AI training tasks. Each of the seven mined tables trains a small model on a file of real public data, fixed at the genesis and scored on held-out records. An eighth task, SPA-10
(vetting of TESS light curves), has draw weight 0: it is never mined and takes one step with every block. Every block therefore advances two models by one step each,
computed by every full node; the miner software computes none of it, and more miners do not train the models faster. Small open models learn modest, verified patterns on
real public data, scored on held-out data, never a discovery. Three of the tasks are vetting tasks on public candidate lists; none is the physics of a table: SWX-04 carries a vetting
task on public Kepler candidates (it predicts the catalogue's confirmed or false-positive disposition for stars held out at random) and SPA-06 one on public TESS candidates. SPA-10 sorts signals already found in TESS light curves (MAST) with the labels of the catalogue of Guerrero et al. 2021. None of the three finds a
planet or claims one. PHY-12 learns a modest correlation on public CMS open data of 2012; it is not a physics result.

Data credits: NOAA GHCN-Daily and NOAA National Hurricane Center HURDAT2 (ATM-03, ATM-04); NASA OMNI2 and the Kp index of GFZ Potsdam, CC BY 4.0 (SWX-01); European Central Bank euro foreign exchange reference rates, modified by computing daily changes, not endorsed by the ECB (FIN-01);
CMS open data of the CERN Open Data portal, CC0 (PHY-12). SWX-04: Catalogue of Kepler candidates of Lissauer et al. 2024 (Planetary Science Journal 5, 152, arXiv 2311.00238), CC BY 4.0, modified: ten columns selected and transformed.
SPA-06: TESS Objects of Interest catalogue of Guerrero et al. 2021 (arXiv 2103.12538), CC BY 4.0, and our measurements on TESS light curves from the Mikulski Archive for Space Telescopes (MAST), modified.
SPA-10: TESS light curves from the Mikulski Archive for Space Telescopes (MAST) and labels of the TESS Objects of Interest catalogue of Guerrero et al. 2021 (arXiv 2103.12538), CC BY 4.0, modified. None of these providers, nor CERN, the CMS experiment or NASA,
endorses Swanomaly or these tables.

Some table READMEs and manifests mention the table conformance and calibration tools and the design documents they follow. Those are not part of this repository; the table sources, their golden vectors and the signed package hashes are.

## Build and test

Linux x86-64 (Debian or Ubuntu names): `build-essential clang libclang-dev pkg-config git`, and the Rust toolchain pinned in `rust-toolchain.toml` (rustup installs it).

```
cargo build --release --locked -p swanomaly-node --no-default-features   # the node for a public network
cargo build --release --locked -p swanomaly-miner
cargo build --release --locked -p swanomaly-pool
```

Run the three commands separately: building the node together with other packages can switch on its development-network feature.
`cargo test --workspace` also builds the desktop application, which needs the Tauri system libraries (WebKitGTK 4.1, librsvg, Ayatana AppIndicator, D-Bus).
The TypeScript packages use pnpm (`pnpm install`, then `pnpm -r test`).

Documentation: [`docs/README.md`](docs/README.md). To report a security problem, follow [`SECURITY.md`](SECURITY.md); to contribute, [`CONTRIBUTING.md`](CONTRIBUTING.md).

Node and pool operators: read [`OPERATORS.md`](OPERATORS.md) and the pool guide [`docs/POOL-OPERATORS.md`](docs/POOL-OPERATORS.md).

## Verify what you download

Releases carry a `SHA256SUMS` file and the table packages are signed; the release public key is published with each release and in the
miner's configuration. Check a download against `SHA256SUMS` before you run it.

## License

Apache License 2.0 (see `LICENSE`). Swanomaly is not endorsed by CERN or any other institution.
