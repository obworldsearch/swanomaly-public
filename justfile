# One entry point for every task (§23.2).
# Rust recipes run in the swanomaly-dev image: `tools/dev.sh just <recipe>` (ADR 0003).
# TypeScript recipes need Node 22 and pnpm 12 (corepack).
set shell := ["bash", "-euo", "pipefail", "-c"]

default: test

# Local devnet: one node with its producer, which mines with the reference simulators; every node replays
# the winning attempt and every paid share (ADR 0139). Indexer and apps join with gates G3 and G5 (Tilt + kind).
dev:
    cargo run -p swanomaly-node -- devnet --data-dir .swanomaly/devnet --rpc 127.0.0.1:28545 --p2p /ip4/127.0.0.1/tcp/28600

# Unit, property and integration tests.
test: test-rust test-py test-ts

test-rust:
    cargo test --workspace

test-ts:
    pnpm -r --if-present test

# Executable specification tests. The differential replay reads a corpus this run has just written
# in the build folder, so a corpus older than the code can never pass for a consensus fault (FQ-223).
test-py: spec-vectors
    d="$(realpath -m "${CARGO_TARGET_DIR:-target}")/spec-vectors" && cd spec-exec && SWANOMALY_SPEC_VECTORS="$d" uv run --frozen pytest -q
    cd ml && UV_PROJECT_ENVIRONMENT="${CARGO_TARGET_DIR:-target}/ml-venv" uv run --frozen pytest -q

# Random block sequences from the node as built here, for the differential test (§21.4, ADR 0015).
spec-vectors seeds="10" blocks="150":
    rm -rf "${CARGO_TARGET_DIR:-target}/spec-vectors" && mkdir -p "${CARGO_TARGET_DIR:-target}/spec-vectors"
    cargo build -q --release -p swanomaly-node --bin spec-vectors
    for s in $(seq 1 {{seeds}}); do cargo run -q --release -p swanomaly-node --bin spec-vectors -- $s {{blocks}} "${CARGO_TARGET_DIR:-target}/spec-vectors/seed-$s.json"; done
    # A sequence with the release of the unlocked vesting founder coins active from block 1 (ADR 0158, the mainnet rule).
    cargo run -q --release -p swanomaly-node --bin spec-vectors -- 102 {{blocks}} "${CARGO_TARGET_DIR:-target}/spec-vectors/release-102.json" 1
    # A sequence with the release active and a founder payout address in the genesis (ADR 0164, the mainnet rule when the founder sets one).
    cargo run -q --release -p swanomaly-node --bin spec-vectors -- 103 {{blocks}} "${CARGO_TARGET_DIR:-target}/spec-vectors/payout-103.json" 1 payout
    cargo run -q --release -p swanomaly-node --bin spec-vectors -- 104 {{blocks}} "${CARGO_TARGET_DIR:-target}/spec-vectors/mainnet-104.json" 1 payout mainnet-rules
    # A sequence with a training-only table (base weight 0, SPA-10), trained on every block (draft of ADR 0172).
    cargo run -q --release -p swanomaly-node --bin spec-vectors -- 105 {{blocks}} "${CARGO_TARGET_DIR:-target}/spec-vectors/training-only-105.json" 1 payout mainnet-rules training-only
    # Three tables only, past the activation delay: the Council's delayed deprecations meet the last table (ADR 0174).
    cargo run -q --release -p swanomaly-node --bin spec-vectors -- 105 2300 "${CARGO_TARGET_DIR:-target}/spec-vectors/council-105.json" 18446744073709551615 - council
    # One long sequence so sponsorship campaigns (720 blocks at least) reach their end. 1,500 blocks also cover a held-out window of the model training (ADR 0142), frozen at block 1439.
    cargo run -q --release -p swanomaly-node --bin spec-vectors -- 101 1500 "${CARGO_TARGET_DIR:-target}/spec-vectors/long-101.json"

# Differential test of the executable specification against the node (§21.4, ADR 0015): the
# sequences are replayed by spec-exec, every verdict and root compared.
spec-diff seeds="10" blocks="150": (spec-vectors seeds blocks)
    d="$(realpath -m "${CARGO_TARGET_DIR:-target}")/spec-vectors" && cd spec-exec && SWANOMALY_SPEC_VECTORS="$d" uv run --frozen pytest -q tests/test_differential.py

# TLA+ models of fork choice and of the public-replay share rounds, checked by TLC (§20.4, ADR 0016, ADR 0139).
tla:
    tools/tla-check.sh

# Deterministic network simulation (§21.1, ADR 0016): the standard scenario at CI length.
netsim seed="1" blocks="20000":
    cargo run -q --release -p swanomaly-netsim -- {{seed}} {{blocks}}

# The weekly one-million-block soak (§21.1, G1 exit criterion of §24.1).
netsim-soak seed="7":
    cargo run -q --release -p swanomaly-netsim -- {{seed}} 1000000 mainnet-ramp

# Golden vectors for every table and available engine (§9.8): the reference simulator as built
# here, then the miner's engines through the same path they mine with.
conformance:
    cargo run -q --release -p swanomaly-conformance -- verify tables/atm-11/v1/golden/v1.json
    cargo run -q --release -p swanomaly-conformance -- verify tables/cli-04/v1/golden/v1.json
    cargo run -q --release -p swanomaly-conformance -- verify tables/phy-06/v1/golden/v1.json
    cargo run -q --release -p swanomaly-conformance -- verify tables/phy-07/v1/golden/v1.json
    cargo run -q --release -p swanomaly-conformance -- verify tables/geo-08/v1/golden/v1.json
    cargo run -q --release -p swanomaly-conformance -- verify tables/swx-03/v1/golden/v1.json
    cargo run -q --release -p swanomaly-conformance -- verify tables/atm-03/v1/golden/v1.json
    cargo run -q --release -p swanomaly-conformance -- verify tables/cli-05/v1/golden/v1.json
    cargo run -q --release -p swanomaly-conformance -- verify tables/phy-02/v1/golden/v1.json
    cargo run -q --release -p swanomaly-conformance -- verify tables/mth-01/v1/golden/v1.json
    cargo run -q --release -p swanomaly-conformance -- verify tables/mth-02/v1/golden/v1.json
    cargo run -q --release -p swanomaly-conformance -- verify tables/atm-04/v1/golden/v1.json
    cargo run -q --release -p swanomaly-conformance -- verify tables/oce-01/v1/golden/v1.json
    cargo run -q --release -p swanomaly-conformance -- verify tables/spa-02/v1/golden/v1.json
    cargo run -q --release -p swanomaly-conformance -- verify tables/swx-01/v1/golden/v1.json
    cargo run -q --release -p swanomaly-conformance -- verify tables/ene-01/v1/golden/v1.json
    cargo run -q --release -p swanomaly-conformance -- verify tables/cyb-01/v1/golden/v1.json
    cargo run -q --release -p swanomaly-conformance -- verify tables/fin-01/v1/golden/v1.json
    cargo run -q --release -p swanomaly-conformance -- verify tables/phy-12/v1/golden/v1.json
    cargo run -q --release -p swanomaly-conformance -- verify tables/phy-12/v2/golden/v2.json
    cargo run -q --release -p swanomaly-conformance -- table GEO-08-V2 verify tables/geo-08/v2/golden/v2.json
    cargo run -q --release -p swanomaly-conformance -- verify tables/mth-04/v1/golden/v1.json
    cargo run -q --release -p swanomaly-conformance -- verify tables/mth-05/v1/golden/v1.json
    cargo run -q --release -p swanomaly-conformance -- verify tables/mth-08/v1/golden/v1.json
    cargo run -q --release -p swanomaly-conformance -- table MAT-09 verify tables/mat-09/v1/golden/v1.json
    cargo run -q --release -p swanomaly-conformance -- table MAT-03 verify tables/mat-03/v1/golden/v1.json
    cargo run -q --release -p swanomaly-conformance -- table TEL-06 verify tables/tel-06/v1/golden/v1.json
    cargo run -q --release -p swanomaly-conformance -- table INF-08 verify tables/inf-08/v1/golden/v1.json
    cargo run -q --release -p swanomaly-conformance -- table FIN-04 verify tables/fin-04/v1/golden/v1.json
    cargo run -q --release -p swanomaly-conformance -- table TEL-01 verify tables/tel-01/v1/golden/v1.json
    cargo run -q --release -p swanomaly-conformance -- table SPA-05 verify tables/spa-05/v1/golden/v1.json
    cargo run -q --release -p swanomaly-conformance -- table SWX-04 verify tables/swx-04/v1/golden/v1.json
    cargo run -q --release -p swanomaly-conformance -- table IND-02 verify tables/ind-02/v1/golden/v1.json
    cargo run -q --release -p swanomaly-conformance -- table ALF-03 verify tables/alf-03/v1/golden/v1.json
    cargo run -q --release -p swanomaly-conformance -- table TEL-04 verify tables/tel-04/v1/golden/v1.json
    cargo run -q --release -p swanomaly-conformance -- table AIS-06 verify tables/ais-06/v1/golden/v1.json
    cargo run -q --release -p swanomaly-conformance -- table AIS-03 verify tables/ais-03/v1/golden/v1.json
    cargo run -q --release -p swanomaly-conformance -- table GEO-10 verify tables/geo-10/v1/golden/v1.json
    cargo run -q --release -p swanomaly-conformance -- table TRN-06 verify tables/trn-06/v1/golden/v1.json
    cargo run -q --release -p swanomaly-conformance -- table AGR-03 verify tables/agr-03/v1/golden/v1.json
    cargo run -q --release -p swanomaly-conformance -- table IND-01 verify tables/ind-01/v1/golden/v1.json
    cargo run -q --release -p swanomaly-conformance -- table MTH-07 verify tables/mth-07/v1/golden/v1.json
    cargo run -q --release -p swanomaly-conformance -- table MTH-10 verify tables/mth-10/v1/golden/v1.json
    cargo run -q --release -p swanomaly-conformance -- table MTH-06 verify tables/mth-06/v1/golden/v1.json
    cargo run -q --release -p swanomaly-conformance -- table INS-01 verify tables/ins-01/v1/golden/v1.json
    cargo run -q --release -p swanomaly-conformance -- table INS-02 verify tables/ins-02/v1/golden/v1.json
    cargo run -q --release -p swanomaly-conformance -- table AIS-04 verify tables/ais-04/v1/golden/v1.json
    cargo run -q --release -p swanomaly-conformance -- table IND-03 verify tables/ind-03/v1/golden/v1.json
    cargo run -q --release -p swanomaly-conformance -- table IND-06 verify tables/ind-06/v1/golden/v1.json
    cargo run -q --release -p swanomaly-conformance -- table SPA-06 verify tables/spa-06/v1/golden/v1.json
    cargo run -q --release -p swanomaly-conformance -- table AIS-01 verify tables/ais-01/v1/golden/v1.json
    cargo run -q --release -p swanomaly-miner -- self-test
    tools/build-engines.sh "${CARGO_TARGET_DIR:-target}/engines"

# Real mining on a local devnet: swanomaly-miner mines ATM-11 blocks (ADR 0019).
miner-devnet blocks="2":
    cargo build -q --release -p swanomaly-node -p swanomaly-miner
    tools/miner-devnet.sh {{blocks}}

# Table packages end to end: engine library, signed package, hash in genesis, mining with the
# packaged engine only (ADR 0021).
package-devnet:
    cargo build -q --release -p swanomaly-node -p swanomaly-miner -p swanomaly-pkg -p engine-atm-11-v1
    tools/package-devnet.sh

# Public replay on three devnet nodes with a real miner: every node replays the winning attempt and every paid share (ADR 0139).
public-replay-devnet blocks="3" height="40":
    cargo build -q --release -p swanomaly-node -p swanomaly-miner
    tools/public-replay-devnet.sh {{blocks}} {{height}}

# Fast sync over P2P from a peer's snapshot, then normal catch-up (ADR 0020).
fast-sync-devnet:
    cargo build -q --release -p swanomaly-node
    tools/fast-sync-devnet.sh

# Enterprise pilot kit (ADR 0063-0066): one private study end to end, tenant zone and Private Compute Cluster as separate
# processes, synthetic input, development settings (no confidential hardware). Needs node next to cargo.
enterprise-pilot dir="":
    tools/enterprise-pilot.sh {{dir}}

# Enterprise service: its own cargo workspace (enterprise/), never part of the public copy.
enterprise-lint:
    cargo fmt --manifest-path enterprise/Cargo.toml -p swanomaly-enterprise -p swanomaly-enterprise-proto -p swanomaly-pcc -p swanomaly-attestation --check
    cargo clippy --manifest-path enterprise/Cargo.toml --workspace --all-targets -- -D warnings

enterprise-test:
    cargo test --manifest-path enterprise/Cargo.toml --workspace

# Postgres tests against a throw-away cluster (ADR 0033).
test-pg:
    tools/test-pg.sh

# Device relay tests against a throw-away Valkey (ADR 0042).
test-valkey:
    tools/test-valkey.sh

# Indexer against a devnet node and a throw-away Postgres (ADR 0040).
indexer-devnet:
    cargo build -q --release -p swanomaly-node -p swanomaly-indexer -p swanomaly-public-api -p swanomaly-miner
    tools/indexer-devnet.sh

# Explorer, website and web wallet on a devnet; open http://localhost:3100, :3200 and :3300 on the
# host (ADR 0040, ADR 0041).
explorer-devnet:
    cargo build -q --release -p swanomaly-node -p swanomaly-indexer -p swanomaly-public-api -p swanomaly-device-relay
    pnpm --filter @swanomaly/explorer --filter @swanomaly/web --filter @swanomaly/wallet-web build
    tools/explorer-devnet.sh

# Explorer terminal and figures compared with the node RPC on a devnet (ADR 0106).
explorer-check:
    cargo build -q --release -p swanomaly-node -p swanomaly-indexer -p swanomaly-public-api
    cargo build -q --release -p swanomaly-discovery --features postgres --bin swanomaly-contribution
    pnpm --filter @swanomaly/explorer --filter @swanomaly/web build
    tools/explorer-check.sh

# Desktop app screens against its real Rust core on a devnet (ADR 0043): open http://127.0.0.1:5173
# on the host (run with SWANOMALY_DEV_PORTS="3100 3200 3300 5173 38550 38560").
desktop-devnet:
    cargo build -q --release -p swanomaly-node -p swanomaly-indexer -p swanomaly-public-api -p swanomaly-device-relay -p swanomaly-desktop-core
    pnpm --filter @swanomaly/explorer --filter @swanomaly/web --filter @swanomaly/wallet-web build
    tools/desktop-devnet.sh

# Mobile app web preview with a simulated rig on a devnet (ADR 0044): open http://localhost:3400
# on the host (run with SWANOMALY_DEV_PORTS="3100 3200 3300 3400 38550 38560"); paste the printed code.
mobile-devnet:
    cargo build -q --release -p swanomaly-node -p swanomaly-indexer -p swanomaly-public-api -p swanomaly-device-relay
    pnpm --filter @swanomaly/explorer --filter @swanomaly/web --filter @swanomaly/wallet-web build
    pnpm --filter @swanomaly/mobile export:web
    tools/mobile-devnet.sh

# §17.10 acceptance suite on a devnet (ADR 0045): axe, overflow, visual regression, seal identity,
# Lighthouse budgets. `just acceptance --update` records new fixtures and baselines.
acceptance *args:
    cargo build -q --release -p swanomaly-node -p swanomaly-indexer -p swanomaly-public-api -p swanomaly-device-relay -p swanomaly-desktop-core
    pnpm --filter @swanomaly/explorer --filter @swanomaly/web --filter @swanomaly/wallet-web build
    pnpm --filter @swanomaly/mobile export:web
    tools/acceptance.sh {{args}}

# Formatting, linters, no_std build, float scan, leak scan, generated-code drift.
lint: lint-rust lint-py lint-ts gen-check
    tools/leak-scan.sh

lint-rust:
    cargo fmt --all --check
    cargo clippy --workspace --all-targets -- -D warnings
    cargo build -p swanomaly-primitives --no-default-features
    tools/release-deps-check.sh
    if [ -f enterprise/Cargo.toml ]; then tools/zone-deps-check.sh && python3 tools/enterprise-workspace-check.py && just enterprise-lint; fi
    tools/float-scan.sh
    tools/pqc-gates.sh --gate 1
    just deny

# The four gates of ADR 0144 D5 before the genesis is signed: 1 (no simd feature in libcrux-ml-dsa) and 3 (NIST vectors, libcrux against fips204) are checked here,
# 2 (upstream release, ownership) and 4 (second reviewer) are listed as MANUAL from docs/analysis/pqc-genesis-gates.md. Offline; exit 1 on a FAIL.
# `just pqc-gates --strict` also fails while a manual item is unticked; `--cases N` sizes the differential test.
pqc-gates *args:
    tools/pqc-gates.sh {{args}}

# Supply chain (ADR 0058): cargo-deny licences (the §22.3 allowlist), bans (duplicate and
# forbidden crates) and sources (crates.io only), offline; part of `lint`.
deny:
    cargo deny --offline check bans licenses sources

# RustSec advisories through cargo-deny. Fetches the advisory database, so it needs network and is
# not part of `lint`; run it before each release and weekly.
deny-advisories:
    cargo deny check advisories

# Bounded-time fuzzing of every decoder of untrusted input (ADR 0058): stable Rust, mutations of
# valid encodings from a devnet chain. Failing inputs land in target/fuzz/<target>/; replay one
# with `cargo run -p swanomaly-fuzz -- --replay <file> --target <name>`.
fuzz seconds="30" *args:
    cargo run -q -p swanomaly-fuzz -- --seconds {{seconds}} --out "${CARGO_TARGET_DIR:-target}/fuzz" {{args}}

# CycloneDX software bills of materials (ADR 0058) in target/sbom/: one per Rust workspace crate
# (cargo-cyclonedx) and one per pnpm workspace package (pnpm's built-in `pnpm sbom`).
sbom:
    tools/sbom.sh "${CARGO_TARGET_DIR:-target}/sbom"

lint-py:
    cd spec-exec && uv run --frozen ruff format --check . && uv run --frozen ruff check . && uv run --frozen mypy swanomaly_spec tests
    cd ml && export UV_PROJECT_ENVIRONMENT="${CARGO_TARGET_DIR:-target}/ml-venv" && uv run --frozen ruff format --check . && uv run --frozen ruff check . && uv run --frozen mypy swanomaly_ml tests

lint-ts:
    pnpm install --frozen-lockfile --silent
    node packages/design-tokens/scripts/check-contrast.mjs
    pnpm -r --if-present run typecheck
    pnpm --filter @swanomaly/sdk run check-generated

# Licence allowlist (§22.3). Needs node next to cargo.
licences:
    cargo metadata --format-version 1 > "${CARGO_TARGET_DIR:-target}/metadata.json"
    node tools/licence-scan.mjs "${CARGO_TARGET_DIR:-target}/metadata.json"
    pnpm licenses list --json -r > "${CARGO_TARGET_DIR:-target}/js-licences.json"
    node tools/licence-scan-js.mjs "${CARGO_TARGET_DIR:-target}/js-licences.json"

# Table Design Documents: no reference is cited from memory (founder rules, 2026-11-21). A DOI
# must match its Crossref record (author, year, title, volume, pages); an ISBN, handle or official
# URL is checked where possible and listed for the founder's manual check. Needs network, so it is
# not part of `lint`; run it before delivering each TDD batch.
citation-check:
    node tools/citation-check.mjs docs/tdd

# Regenerate API clients, GraphQL types and design tokens.
gen:
    python3 -I tools/gen_fixmath_constants.py > crates/swanomaly-fixmath/src/constants.rs
    pnpm --filter @swanomaly/design-tokens build

# Generated code is never edited by hand: fail on drift (§23.3).
gen-check:
    diff <(python3 -I tools/gen_fixmath_constants.py) crates/swanomaly-fixmath/src/constants.rs

# End-to-end suites against the devnet (§21.1).
e2e:
    @echo "End-to-end suites arrive with gate G4 (mine, replay, catalogue, review)."
    @exit 1

# Founder addendum 2026-11-25 §0.2: verified, GnuPG-encrypted copy of the latest bundle on a
# plugged-in drive (run on the host, not through tools/dev.sh): `just backup-export E:/`.
backup-export dest:
    bash tools/backup-export.sh {{dest}}
