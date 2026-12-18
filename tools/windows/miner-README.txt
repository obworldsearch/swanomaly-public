Swanomaly Miner @VERSION@ - command line, Windows 64-bit
=======================================================

This is the command-line miner of Swanomaly. It is made for the public testnet. Testnet
coins are not money: they are for testing the network and the miner.

What you need
-------------
* Windows 10 or 11, 64-bit, with an internet connection.
* A payout address of the testnet (create one with the Swanomaly Miner desktop app, or use any
  testnet address you control).

The miner uses the processor. Graphics-card (GPU) engines for Windows are coming: this build
accepts --gpu but has no Windows GPU engine yet, so it mines with the processor.

1. Check the file you received
------------------------------
In PowerShell, compare the result with the SHA-256 published next to the download:

    Get-FileHash .\swanomaly-miner-@VERSION@-windows-x64.zip -Algorithm SHA256

This build is not signed with a Windows code-signing certificate. A SHA-256 only tells you the
file is the one that was listed: get the value from a source you trust.

Windows may stop an unsigned program. A SmartScreen warning can be passed with "More info", then
"Run anyway", once you have checked the file. Windows 11 "Smart App Control", when it is on, is
stricter: it can block the program and offers no way to allow only this one. We do not ask you to
turn a Windows protection off.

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
    .\swanomaly-miner.exe --payout YOURADDRESS --node @NODE@ --package-source @PACKAGES@ --release-key @RELEASE_KEY@

YOURADDRESS is the address of your wallet. A new wallet gives a hybrid (quantum-resistant) address by
default; use that one. The miner accepts hybrid and classical addresses.

--node is the public testnet node, --package-source the place the signed table packages are
downloaded from, and --release-key the public key those packages must be signed with (a public
key, not a secret). Put them in miner.toml (section 4) to type them once.

Engines are not inside the zip: for each table the network asks for, the miner downloads the
table's signed package, checks its signature and the hash recorded on the chain, and only then
loads the engine (the AVX2 build when your processor has AVX2, the portable build otherwise).
Packages are cached, so each one is downloaded once. A package that fails a check is refused and
never run.

Useful options:

    --threads 4         use 4 processor threads (default: all of them)
    --blocks 1          stop after one published block
    --node URL          use another node, for example http://127.0.0.1:28546 for a local one
    --pool ADDRESS      mine for a pool: the miner then accepts only templates that pay
                        exactly the pool address, and --payout is your worker address
    --gpu               use the GPU engine of a package (coming on Windows: not available yet)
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

    [packages]
    sources = ["@PACKAGES@"]
    release_key = "@RELEASE_KEY@"

    [devices]
    cpu = { enabled = true, threads = "auto" }

Where files go
--------------
Downloaded table packages are cached in %LOCALAPPDATA%\Swanomaly\packages
(set [packages] cache or --packages-cache to change it). To remove the miner, delete the
extracted folder and that cache folder.

Help
----
    .\swanomaly-miner.exe --help
