Optional: run your own node while you mine (swanomaly-node and the folder network/ are next to the miner)

  swanomaly-miner --local-node --payout <your address>

The engine packages are in network/packages. Add --gpu for an NVIDIA card. Without --local-node the miner uses a remote node, as before: that stays the default.

The node checks every block on your computer and the miner asks it for work. Mining starts only once the node is in step
with its peers, and stops while it is not. It does not make the model learn more or faster: every node computes the same
single training step per block, so your computer computes it once more.

The node keeps its database in the miner's cache folder (next to the engine packages), recent blocks only unless
--node-archive is given. Its log is node.log in that folder. It needs a correct clock and an outgoing internet connection.
Linux: glibc 2.38 or later (for example Ubuntu 24.04).
