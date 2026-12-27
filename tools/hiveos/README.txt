Swanomaly Miner for HiveOS (custom miner)
=========================================

Install: in the Hive web console, Flight Sheets > Miner: Custom > Setup Miner Config > "Installation URL"
= the link of swanomaly-miner-hiveos-@VERSION@.tar.gz from the download page (check its SHA-256 first).

Needs a HiveOS image based on Ubuntu 22.04 or later: a rig on Ubuntu 20.04 or older cannot run this program (it needs glibc 2.34).

Fields of the flight sheet
  Miner name        swanomaly-miner-hiveos (Hive fills it from the link)
  Installation URL  the .tar.gz link
  Hash algorithm    leave empty
  Wallet and worker %WAL%  (put your Swanomaly payout address in the wallet)
  Pool URL          your node's gRPC endpoint (empty: the default public node of this release)
  Extra config      optional arguments, for example  --threads 12   or   --mode cpu+gpu   or   --pool <pool address>

Devices: the miner uses the CPU by default. In Extra config, --mode chooses: cpu (Intel or AMD processor only), gpu (NVIDIA cards only),
cpu+gpu (both at the same time) or auto (measures CPU, cards and both, keeps the fastest; --gpu is the same). Without --gpu-device every NVIDIA card
mines; on some rigs cpu+gpu gives less than the cards alone (they share power and cores): compare with auto. --gpu-device 0,2 picks cards
by their HiveOS (PCI) order. Mining on several cards is experimental: it has not been validated on several physical cards yet; --threads sets the CPU threads. A card mines a table when its package
carries an engine for it (Linux x86-64 packages). The stats line of the log shows the rate of each device (devices=cpu:...,gpu0:...).
Engines are downloaded as signed table packages and checked before they run: the miner refuses anything not signed by the release key
in the file miner.args. Hive shows attempts per second as kH/s.

Scientific computing (optional, separate program)
swanomaly-science is not the miner: HiveOS never starts it. It is voluntary and unpaid (no coins, no reward). To take part, from a shell
on the rig:
  /hive/miners/custom/swanomaly-miner-hiveos/swanomaly-science --opt-in --cpu-threads 1
Run it without options to read what it does; --help lists the limits (threads, graphics card, memory, network). It notices a running
swanomaly-miner and uses only what mining leaves free: without --threads in Extra config the miner takes every core, and with --gpu the
card. Ctrl-C stops it.
