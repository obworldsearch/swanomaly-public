# Running an independent node

A node checks every block itself by replaying it. It earns nothing by itself and asks nobody for permission.

## Requirements

- Linux x86-64 with glibc 2.38 or later (Ubuntu 24.04, Debian 13). No Windows or macOS node is published.
- A correct clock (NTP) and an internet connection. No graphics card.
- No sizing figure for a long chain has been measured yet: watch your disk, memory and processor.

## Files

From https://swanomaly.org/download: node program, genesis file, data files of the models (`<table id>.rds`), genesis hash and first peers. Check each against `SHA256SUMS` and its signature.

## Start

```sh
mkdir real-data && tar -xzf swanomaly-real-data-<label>.tar.gz -C real-data
./swanomaly-node genesis check swanomaly-genesis-mainnet.json --real-data-dir ./real-data   # compare the printed genesis hash
./swanomaly-node init --data-dir ./data --genesis swanomaly-genesis-mainnet.json
./swanomaly-node run --data-dir ./data --real-data-dir ./real-data \
  --p2p /ip4/0.0.0.0/tcp/18600 --rpc 127.0.0.1:18545 \
  --bootnode <first peer> --bootnode <second peer>
```

Give `--real-data-dir` and `--bootnode` at every start. The node stops if a data file is missing or does not have the hash written in the genesis. Keep the RPC port on 127.0.0.1 and never share the data folder, which holds the node's identity and admin token.

## Is it in step?

```sh
curl -s -H 'content-type: application/json' \
  -d '{"jsonrpc":"2.0","id":1,"method":"get_network_info","params":{}}' http://127.0.0.1:18545/
```

`peers` must be above 0 and `height` must reach the height the explorer shows.

## Mining on your node

Add `--grpc 127.0.0.1:18546` to the run command and start the miner with `--node http://127.0.0.1:18546`. A node that is catching up hands out no work. The miner can also start the node itself (`--local-node`, with the `network/` folder next to it).

## Options

| Option | Effect |
| --- | --- |
| `--prune` | Keep only the last 10,000 block bodies |
| `--fast-sync <height>:<hash>` | Start from a peer's state snapshot at a block you trust |
| `--max-inbound N` | Inbound peer limit (default 125) |
| `--reorg-guard N` | Deepest reorganisation accepted without your confirmation (default 720) |
| `--metrics <addr>` | Prometheus metrics, on a private address only |
| `--upnp` | Ask the home router to forward the `--p2p` ports (off by default) |
| `--announce-port <port>` | The port is forwarded on the router by hand: tell peers the public address they see, with this port |
| `--serve-limit-mb-per-hour N` | Ceiling on the chain data given to peers |

## Letting other nodes connect from behind a home router

A node behind a router can use the network but other nodes cannot reach it, so it does not help newcomers. This is optional; the node and mining work the same without it. Only the peer-to-peer port is to be opened, never the RPC, gRPC or metrics ports.

By hand:

1. In the router's settings, give the computer a fixed address on the home network (DHCP reservation).
2. Add two port forwarding rules to that address: TCP 18600 and UDP 18600, external port 18600.
3. On the computer, allow the node program to receive connections on that port (Windows asks at the first start; on Linux open TCP and UDP 18600 in the firewall if there is one).
4. Start the node with `--p2p /ip4/<address of the computer>/tcp/18600 --p2p /ip4/<address of the computer>/udp/18600/quic-v1 --announce-port 18600 --max-inbound 16`.

In the desktop app: "Network and pool" > "Help the network", tick "I forward the port myself".

Automatically: `--upnp` instead of `--announce-port` (in the app: leave the box unticked) asks the router itself, when UPnP is turned on in the router. The rule is removed when the node stops, and lapses within an hour if it is killed.

It cannot work when the provider shares one public IPv4 address between subscribers (some fibre, cable and most mobile connections); ask the provider for a dedicated address.

To check: from a connection outside your home, try TCP port 18600 of your public address. The app says "Reachable" only once a node on a public address has connected to yours.

To undo: turn the option off (or remove `--upnp`), then check in the router that no rule for port 18600 remains; delete the rules you added by hand.
