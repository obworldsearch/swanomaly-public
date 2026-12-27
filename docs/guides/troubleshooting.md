# Troubleshooting

| Symptom | Likely cause | What to do |
| --- | --- | --- |
| Node stops at start about a data file | `--real-data-dir` missing, wrong or incomplete | Use the data files of the release; check `SHA256SUMS` |
| `genesis check` prints another hash | Wrong genesis file | Download it again and compare with the published hash |
| `TABLE BUILD MISMATCH` | Program does not match the network's tables | Install the release of this network; do not edit the genesis |
| `peers` stays 0 | Wrong `--bootnode`, firewall, or clock | Check the peer addresses, NTP, and TCP 18600 |
| Miner gets no work | Node is catching up or has no peers | Wait until the node is in step; see `get_network_info` |
| Miner refuses every template | Template pays another address than `--payout` (or `--pool`) | Check the addresses; do not use an endpoint you do not trust |
| Miner refuses a package | Signature or hash does not match the release key | Use the published package address and key; never skip the check |
| `--gpu` has no effect | No NVIDIA driver, or no engine for the host in the package | `nvidia-smi`; read the miner's warning |
| Local node does not start | `network/` folder or `swanomaly-node` not next to the miner | Use `--network-dir` and `--node-bin`; read `node.log` |
| Version `glibc` error | Linux too old | glibc 2.38 or later |

When you report a problem, give the program version, the system and the last lines of the log. Never send keys, recovery words or the node's data folder. Security problems: [`../../SECURITY.md`](../../SECURITY.md).
