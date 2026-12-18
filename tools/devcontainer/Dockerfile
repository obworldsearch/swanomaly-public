# Swanomaly developer and CI image (ADR 0003).
# The host does not need Rust: every Rust task runs in this image through `tools/dev.sh` or `just`.
# Version 2 adds libclang-dev, which bindgen needs to build librocksdb-sys (ADR 0014).
# Version 3 adds uv for the Python executable specification in spec-exec/ (§23.3, ADR 0015).
# Version 4 adds a Java runtime and the TLA+ tools for the models in tla/ (§20.4, ADR 0016).
# Version 5 adds SoftHSM 2, the PKCS#11 token that stands in for the members' HSMs (ADR 0027).
# Version 6 adds PostgreSQL for the platform database tests (ADR 0033).
# Version 7 adds Node 26.13.1 and pnpm 12.21.0 for the web, desktop and mobile apps (ADR 0040).
# Version 8 adds Valkey (Debian's valkey-server, BSD-3-Clause) for the device relay tests (ADR 0042).
# Version 9 adds the Linux system libraries Tauri 2 builds against (WebKitGTK 4.1, librsvg, the
# Ayatana tray indicator, D-Bus for the Secret Service keychain) and Xvfb to start the desktop app
# headless (ADR 0043). They are system libraries the app links dynamically; nothing is vendored.
# Version 10 adds Debian's Chromium and DejaVu fonts for the §17.10 acceptance suite (ADR 0045):
# axe, Lighthouse and screenshots run on a distribution browser, never one downloaded by a tool.
# Version 11 adds cargo-deny 0.22.1 (MIT OR Apache-2.0) and cargo-cyclonedx 0.5.10 (Apache-2.0),
# built from crates.io with their lock files, for `just deny` and `just sbom` (ADR 0058).
FROM rust:1.100.0-slim-trixie

COPY --from=ghcr.io/astral-sh/uv:0.13.9 /uv /uvx /usr/local/bin/
COPY --from=node:26.13.1-trixie-slim@sha256:e6bedef217677b276c591795e169840edd9096dbf13f29df8ef8d1856b8820bc /usr/local/bin/node /usr/local/bin/node
COPY --from=node:26.13.1-trixie-slim@sha256:e6bedef217677b276c591795e169840edd9096dbf13f29df8ef8d1856b8820bc /usr/local/lib/node_modules/npm /usr/local/lib/node_modules/npm
ADD --checksum=sha256:936a262061c914694dfd669a543be24573c45d5aa0ff20a8b96b23d01e050e88 \
    https://github.com/tlaplus/tlaplus/releases/download/v1.7.4/tla2tools.jar /opt/tla/tla2tools.jar

RUN rustup component add rustfmt clippy llvm-tools \
 && apt-get update \
 && apt-get install -y --no-install-recommends \
      just git ca-certificates pkg-config clang libclang-dev binutils python3 python3-venv \
      openjdk-25-jre-headless softhsm2 postgresql valkey-server \
      libwebkit2gtk-4.1-dev librsvg2-dev libayatana-appindicator3-dev libdbus-1-dev xvfb xauth \
      chromium fonts-dejavu-core \
 && rm -rf /var/lib/apt/lists/* \
 && chmod 0644 /opt/tla/tla2tools.jar \
 && ln -s ../lib/node_modules/npm/bin/npm-cli.js /usr/local/bin/npm \
 && ln -s ../lib/node_modules/npm/bin/npx-cli.js /usr/local/bin/npx \
 && npm install -g --ignore-scripts pnpm@12.21.0 \
 && npm cache clean --force \
 && pnpm config set --global store-dir /target/pnpm-store

RUN CARGO_BUILD_JOBS=3 cargo install --locked --root /usr/local/cargo cargo-deny@0.22.1 cargo-cyclonedx@0.5.10 \
 && rm -rf /usr/local/cargo/registry /usr/local/cargo/git

ENV CARGO_TARGET_DIR=/target \
    CARGO_TERM_COLOR=always \
    RUST_BACKTRACE=1 \
    CC=clang \
    CXX=clang++ \
    UV_PYTHON_DOWNLOADS=never \
    UV_PROJECT_ENVIRONMENT=/target/spec-exec-venv \
    UV_CACHE_DIR=/target/uv-cache \
    TLA_TOOLS=/opt/tla/tla2tools.jar \
    SWANOMALY_PKCS11_MODULE=/usr/lib/softhsm/libsofthsm2.so \
    NEXT_TELEMETRY_DISABLED=1

WORKDIR /work
