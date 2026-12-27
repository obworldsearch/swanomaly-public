# Contributing

Problem reports, fixes, tests and documentation are welcome under the Apache License 2.0.

1. For a security problem, do not open an issue: follow [`SECURITY.md`](SECURITY.md).
2. Say what you want to change before a large piece of work. A change of consensus or of money rules needs a decision record and an announced upgrade ([guide](docs/guides/upgrades.md)); it is not merged as an ordinary patch.
3. Build and test as in the [developer guide](docs/guides/developer.md). Add a test that fails without your change.
4. Consensus code: integers and fixed point only, no floating point, no dependence on the machine.
5. Keep claims factual: nothing is called a discovery, a validation or a partnership that is not one.
6. Never commit keys, tokens, server addresses or personal data.

## Before you open a pull request

On Linux x86-64, with the tools listed in the [developer guide](docs/guides/developer.md) (the desktop application also needs the development packages of WebKitGTK 4.1, librsvg, AppIndicator and D-Bus):

```sh
cargo test --locked --workspace
cargo clippy --locked --workspace --all-targets -- -D warnings
pnpm install --frozen-lockfile && pnpm -r build && pnpm -r test
```

Format the Rust files you change with `rustfmt`; do not reformat files you did not change.

## What a pull request says

- What it changes and why, in a few lines.
- What you ran and what it reported, including what you could not run.
- For a change to a table engine: the output of `swanomaly-miner self-test`.

## Licence of contributions

A contribution is offered under the licence of the files it changes (see [`LICENSE`](LICENSE)). Add no code, data or model you do not have the right to offer under it, and name the source of anything you did not write.
