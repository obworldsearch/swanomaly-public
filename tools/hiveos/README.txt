Swanomaly Miner for HiveOS (custom miner)
=========================================

Install: in the Hive web console, Flight Sheets > Miner: Custom > Setup Miner Config > "Installation URL"
= the link of swanomaly-miner-@VERSION@-hiveos.tar.gz from the download page (check its SHA-256 first).

Fields of the flight sheet
  Miner name        swanomaly
  Installation URL  the .tar.gz link
  Hash algorithm    leave empty
  Wallet and worker %WAL%  (put your Swanomaly payout address in the wallet)
  Pool URL          your node's gRPC endpoint (empty: the default public node of this release)
  Extra config      optional arguments, for example  --threads 12   or   --gpu   or   --pool <pool address>

The miner uses the CPU; with --gpu it uses the card's engine when the table package carries one (Linux x86-64 packages).
Engines are downloaded as signed table packages and checked before they run: the miner refuses anything not signed by the release key
in the file miner.args. Hive shows attempts per second as kH/s.
