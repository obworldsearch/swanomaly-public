# Swanomaly

Swanomaly is a proof-of-work chain whose work is useful: miners run verified scientific simulations, and every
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

## The mainnet launch set

The mainnet draws one of seven tables for each block, at equal weight: ATM-03 (extreme rainfall), ATM-04 (tropical cyclone intensity), SWX-01 (geomagnetic superstorm),
SWX-04 (ionospheric blackout), SPA-06 (superflare), FIN-01 (market crash) and PHY-12 (dimuon bump search). The public testnet runs its own, wider set of twelve tables.

Each of the seven also trains a small model on a file of real public data, fixed at the genesis and scored on held-out records. Small open models learn modest, verified patterns on
real public data, scored on held-out data, never a discovery. Two of the tasks are vetting tasks on public candidate lists and are not the physics of their tables: SWX-04 carries a vetting
task on public Kepler candidates (it predicts the archive's confirmed or false-positive disposition for stars held out at random) and SPA-06 one on public TESS candidates. Neither finds a
planet or claims one. PHY-12 learns a modest correlation on public CMS open data of 2012; it is not a physics result.

Data credits: NOAA GHCN-Daily and NOAA National Hurricane Center HURDAT2 (ATM-03, ATM-04); NASA OMNI2 and the Kp index of GFZ Potsdam, CC BY 4.0 (SWX-01); European Central Bank euro foreign exchange reference rates, modified by computing daily changes, not endorsed by the ECB (FIN-01);
CMS open data of the CERN Open Data portal, CC0 (PHY-12). This research has made use of the NASA Exoplanet Archive, which is operated by the California Institute of Technology, under
contract with the National Aeronautics and Space Administration under the Exoplanet Exploration Program (SWX-04, SPA-06); the archive asks to be cited as Christiansen et al. (2025), Planetary Science Journal, DOI 10.3847/PSJ/ade3c2. None of these providers, nor CERN, the CMS experiment or NASA,
endorses Swanomaly or these tables.

Some table READMEs and manifests mention the table conformance and calibration tools and the design documents they follow. Those are not part of this repository; the table sources, their golden vectors and the signed package hashes are.

## Build and test

```
cargo build --release
cargo test --workspace
```

The Rust toolchain is pinned in `rust-toolchain.toml`. The TypeScript packages use pnpm (`pnpm install`, then `pnpm -r test`).

## Verify what you download

Releases carry a `SHA256SUMS` file and the table packages are signed; the release public key is published with each release and in the
miner's configuration. Check a download against `SHA256SUMS` before you run it.

## License

Apache License 2.0 (see `LICENSE`). Swanomaly is not endorsed by CERN or any other institution.
