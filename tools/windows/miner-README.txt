Swanomaly Miner @VERSION@ - command line, Windows 64-bit
=======================================================

This is the command-line miner of Swanomaly, made for the mainnet. The public testnet is
closed. Mining uses electricity and wears hardware; rewards are not guaranteed.

What you need
-------------
* Windows 10 or 11, 64-bit, with an internet connection.
* A payout address (create one with the Swanomaly Miner desktop app, or use any address you
  control).

The miner uses the processor; with --gpu it also uses an NVIDIA graphics card, through the CUDA
engine of each table's signed package and the NVIDIA driver already on your PC.

1. Check the file you received
------------------------------
In PowerShell, compare the result with the SHA-256 published next to the download:

    Get-FileHash .\swanomaly-miner-@VERSION@-windows-x64.zip -Algorithm SHA256

Then check its signature (the .minisig file) with the free minisign tool and the public key
published on https://swanomaly.org/download:

    minisign -Vm .\swanomaly-miner-@VERSION@-windows-x64.zip -P <public key>

This build is not signed with a Windows code-signing certificate. A SHA-256 only tells you the
file is the one that was listed: get the value from a source you trust.

Windows may stop an unsigned program. A SmartScreen warning can be passed with "More info", then
"Run anyway", once you have checked the file. Windows 11 "Smart App Control", when it is on, is
stricter: it can block the program and offers no way to allow only this one. We never ask you to
turn off your antivirus or a Windows protection.

2. First run
------------
Extract the zip, open PowerShell in the extracted folder, then:

    .\swanomaly-miner.exe --version
    .\swanomaly-miner.exe self-test
    .\swanomaly-miner.exe benchmark --seconds 10

"self-test" checks the built-in engine against all of its golden vectors and must report them
all, for example "1000/1000 golden vectors". If it does not, do not mine. "benchmark" prints how many attempts per second your
processor makes.

3. Mine
-------
    .\swanomaly-miner.exe --payout YOURADDRESS --node @NODE@

YOURADDRESS is the address of your wallet. A new wallet gives a hybrid (quantum-resistant) address by
default; use that one. The miner accepts hybrid and classical addresses. Add --gpu for an NVIDIA card,
and --pool POOLADDRESS with the pool's endpoint in --node to mine for a pool.

On the mainnet the miner knows where the signed table packages are and which public key they must be
signed with; --package-source and --release-key override both.

When the zip has a network\packages folder, the engines come with it and nothing is downloaded for
them. In both cases the miner checks a package's signature and the hash recorded on the chain before
it loads the engine (the AVX2 build when your processor has AVX2, the portable build otherwise). A
package that fails a check is refused and never run. There is no engine built into the program for the
mainnet tables: without its package a table is not mined.

With your own node (when the zip has swanomaly-node.exe; see LOCAL-NODE.txt):

    .\swanomaly-miner.exe --local-node --payout YOURADDRESS

Useful options:

    --threads 4         use 4 processor threads (default: all of them)
    --blocks 1          stop after one published block
    --node URL          use another node, for example http://127.0.0.1:28546 for a local one
    --pool ADDRESS      mine for a pool: the miner then accepts only templates that pay
                        exactly the pool address, and --payout is your worker address
    --gpu               also mine on an NVIDIA card (the faster of processor and card per table)
    --no-builtin        use only engines from signed packages, never the built-in ones

Press Ctrl+C to stop. Mining keeps the processor busy: watch your temperatures, and keep a
laptop plugged in and ventilated.

4. Configuration file (optional)
--------------------------------
Save this as miner.toml and run  .\swanomaly-miner.exe --config miner.toml

    [node]
    endpoint = "@NODE@"

    [wallet]
    payout_address = "YOURADDRESS"

    [devices]
    cpu = { enabled = true, threads = "auto" }

Scientific computing (optional, separate program)
-------------------------------------------------
swanomaly-science.exe is not the miner and is never started by it. It is voluntary and unpaid:
no coins, no reward. Run it without options to read what it does, then, if you want to take part:

    .\swanomaly-science.exe --opt-in --cpu-threads 1

On Windows it cannot see what the miner uses: give it --mining-threads N (and --gpu-mining when
the card mines) so that mining keeps priority. --help lists the limits. Ctrl+C stops it.

Where files go
--------------
Downloaded table packages are cached in %LOCALAPPDATA%\Swanomaly\packages
(set [packages] cache or --packages-cache to change it). To remove the miner, delete the
extracted folder and that cache folder.

Help
----
    .\swanomaly-miner.exe --help
