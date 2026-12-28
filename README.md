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
- `tables/`: the simulators of the mining tables (the seven tables of the genesis, and ATM-11, the reference table of the miner and the tests), their engines (CPU and CUDA sources) and their golden test vectors.
- `packages/`, `apps/`: the TypeScript SDK and wallet libraries, and the desktop, mobile, web, explorer and wallet applications.
- `spec-exec/`, `tla/`, `ml/`: the executable specification checks, the TLA+ models and the analysis code.

Design documents and operations material are not part of this repository.

## Status

The mainnet has been running since 27 December 2026. The programs, the genesis file, the data files of the models and their checksums are on https://swanomaly.org/download.
Nodes and miners must run release 0.1.0-mainnet.6 or a later one: it carries the protocol upgrade of block 300. What each release changed is in
[`docs/guides/release-notes.md`](docs/guides/release-notes.md).

## The tables

The mainnet draws one of six tables for each block, at equal weight: ATM-04 (tropical cyclone intensity), SWX-01 (geomagnetic superstorm), SWX-04 (ionospheric blackout),
SPA-06 (superflare), FIN-01 (market crash) and PHY-12 (dimuon bump search). The genesis had a seventh, ATM-03 (extreme rainfall), which was withdrawn from the draw at block 302.

The genesis wrote eight AI training tasks. Each mined table trains a small model on a file of real public data, fixed at the genesis and scored on held-out records; the model of ATM-03 is paused since that table left the draw. The eighth task, SPA-10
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

## Roadmap

| Period | Step | What it covers |
| --- | --- | --- |
| December 2026 | Foundation (done) | Public testnet completed, mainnet launched, source code published |
| January to February 2027 | Ecosystem | Network optimization, new mining pools, improved tools, community growth, and a first exchange listing as a priority |
| March to April 2027 | Scientific intelligence | Measurable on-chain AI results, expansion of the Discovery Engine, validation of new research tables |
| May to June 2027 | Sponsored scientific computing | Companies and research institutions sponsor scientific simulations directly in SWNM |

These are targets, not promises. More on https://swanomaly.org/roadmap and in section 11 of the [white paper](docs/whitepaper/WHITEPAPER.md).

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
