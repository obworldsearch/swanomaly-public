# CPU mining

A processor is enough to take part. A graphics card is much faster on every launch table ([NVIDIA guide](nvidia-miner.md)), so expect a smaller share with a processor alone. Nobody can promise a result.

## What you need

- The miner for your system, from the download page, checked against `SHA256SUMS` and its `minisign` signature. On Windows, check both before you run the program: it has no commercial Windows certificate, so SmartScreen may warn of an unknown publisher (More info, then Run anyway), and Windows 11 Smart App Control, when it is on, blocks it with no Run anyway. Never turn off your antivirus or a Windows protection for it.
- A payout address (`swnm1...`) from your wallet. Mining needs no private key: never give one to the miner.
- A correct clock and an internet connection.

## Steps

```sh
chmod +x swanomaly-miner
./swanomaly-miner self-test            # must report that every golden vector matches
./swanomaly-miner benchmark --table 1011   # built-in reference table: measures your processor
./swanomaly-miner --node <node endpoint> --package-source <package address> --release-key <package key> --payout <your address>
```

The node endpoint, the package address and the package key of the network are printed on the mining page of the website. The miner downloads the table packages itself and uses only packages whose signature it has verified.

## Useful options

| Option | Effect |
| --- | --- |
| `--threads N` | Limit the processor threads |
| `--blocks N` | Stop after N blocks |
| `--pool <address>` | Mine for a pool: only templates paying that address are accepted |
| `--local-node` | Start `swanomaly-node` next to the miner and mine on it ([node guide](independent-node.md)) |
| `--config file.toml` | Keep the settings in a file (`[node]`, `[wallet]`, `[devices]`, `[packages]`) |

`swanomaly-miner --help` lists every option.

## What you earn

In the first era, once the 30-day launch ramp is over, a block of 10 SWNM pays 1.00 to the Development Fund, 2.70 to the block winner (plus half of the fees) and 6.30 to the share pool. A block pays at most 128 shares of its own round, each worth 1/1,024 of the pool, half to the miner of the share and half to the builder of the block (about 65 % of the miner portion to builders and 35 % to share miners once the pool has filled, measured on a development chain over 400 blocks: 65.1 % and 34.9 %). The reward starts at 75 % and rises to 100 % over the first 21,600 blocks, and halves every 1,000,000 blocks.
