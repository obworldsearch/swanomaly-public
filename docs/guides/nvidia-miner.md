# NVIDIA mining

Read the [CPU guide](cpu-miner.md) first: the files, the checks and the options are the same.

- Install the current NVIDIA driver (on WSL2: the Windows driver, not one inside Ubuntu) and check that `nvidia-smi` lists the card.
- Choose the devices with `--mode`: `cpu` (the default), `gpu` (NVIDIA cards only), `cpu+gpu` (both at once) or `auto` (measures the processor, the cards and both together for each table and keeps the fastest; `--gpu` is the same). `--gpu-device 0,2` picks cards; without it every NVIDIA card mines.
- **Mining on several graphics cards is experimental:** it is covered by tests, and has not yet been validated on several physical cards. A card whose engine fails is left out until the miner restarts. Cards are numbered by the CUDA driver; on a computer with different cards, set `CUDA_DEVICE_ORDER=PCI_BUS_ID` so that the numbers are those of `nvidia-smi` (the HiveOS package does).
- The GPU engine comes inside the signed table package. If a package has no engine for your host, the miner warns and uses the processor.

## What to expect

All seven launch tables have a CUDA engine. The speed gain differs a lot between tables (from about 4 times to more than 50 times in attempts per second on the one laptop measured; see the table on the mining page of the website). Your figures will differ. These are speeds of one machine, not earnings.

Check temperature and power limits yourself; the miner does not overclock or control fans. Electricity and hardware wear are your cost.

Other graphics cards (AMD, Intel, Apple) have no engine.
