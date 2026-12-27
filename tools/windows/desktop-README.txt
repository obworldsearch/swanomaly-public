Swanomaly Miner desktop app @VERSION@ - Windows 64-bit installer
================================================================

File: swanomaly-desktop-@VERSION@-setup.exe

PART A - FOR PEOPLE WHO DOWNLOAD THE APP
----------------------------------------

What it is
  The Swanomaly Miner desktop app: a window and a tray icon to create or restore a wallet, mine
  and see your balance. It is made for the Swanomaly mainnet. The public testnet is closed.
  Your wallet keys stay on your computer, sealed with your password.

What you need
  Windows 10 or 11, 64-bit, an internet connection. The app uses Microsoft Edge WebView2, which
  is part of Windows 11 and of current Windows 10. If your PC does not have it, the installer
  downloads Microsoft's small WebView2 setup from Microsoft the first time it is needed.

Install
  1. Compare the file with the SHA-256 published next to the download (PowerShell):
         Get-FileHash .\swanomaly-desktop-@VERSION@-setup.exe -Algorithm SHA256
     Then check its signature (the .minisig file) with the free minisign tool and the public key
     published on https://swanomaly.org/download:
         minisign -Vm .\swanomaly-desktop-@VERSION@-setup.exe -P <public key>
  2. Double-click the file. It installs for your Windows account only, in
     %LOCALAPPDATA%\Swanomaly Miner. It does not ask for administrator rights.
  3. Start "Swanomaly Miner" from the Start menu. Silent install, for a script:
         .\swanomaly-desktop-@VERSION@-setup.exe /S
     Uninstall: Settings > Apps > Swanomaly Miner, or run uninstall.exe in the install folder.

This build is not signed with a Windows code-signing certificate
  Check the SHA-256 and the signature before running it. Windows may then stop it: SmartScreen shows
  "Windows protected your PC" and an unknown publisher (use "More info", then "Run anyway").
  Windows 11 "Smart App Control", when it is on, is stricter: it can block the installer and offers
  no way to allow only this one. We never ask you to turn off your antivirus or a Windows
  protection. The file can still be used on a PC where Smart App Control is off.

Start with Windows (off unless you turn it on)
  "Settings" > "Start with Windows" starts the app minimised when you sign in. It does not mine
  by itself: "Also resume mining" is a separate choice, off unless you turn it on; then mining
  that was on when the computer stopped resumes with the node you chose, and mining you had
  stopped stays stopped. It concerns your Windows account only and uninstalling removes it.
  Only one copy of the app runs at a time: opening it again brings the first one forward.

First launch
  The app opens on a welcome screen: "Create a wallet" (write the 24 words on paper, they are the
  only way back), "Import a recovery phrase", or "Payout address only" (mine for an address you
  already have, with no wallet on this PC), then press Start mining. The first time a table is drawn, the app
  takes that table's signed engine package (from the network\packages folder of the install when the
  download carries it, else from the package address), checks its signature and the hash recorded on
  the chain, and only then runs it. Nothing unsigned is ever run.

Your own node
  The app runs a node on this computer when the download includes it and the computer has at least
  4 processor threads, 8 GB of memory and 10 GB free: it checks every block itself,
  and it uses disk space, memory and bandwidth. While it downloads the chain, or if it stops, mining
  goes through a public node. "Network and pool" > Node > "Remote node" turns it off.

Help the network (optional, off unless you turn it on)
  "Network and pool" > "Help the network" lets other computers connect to your node. Nothing
  changes in your router until you read the notice and agree. Only the node's peer-to-peer port is
  opened (TCP and UDP 18600 by default), never your wallet. Windows may ask to allow the node
  program through its firewall: without that, nobody can connect. "Turn off" removes the rule the
  app asked for; a rule you added yourself in the router is yours to remove.
  The app has no automatic update in this build: new versions come from the download page.

PART B - FOR THE FOUNDER: WHAT IS LEFT TO DO BEFORE PUBLISHING (not for download)
---------------------------------------------------------------------------------

No key was used by the build and nothing is signed. docs/runbooks/mainnet-release-rebuild.md is
the order of the steps. What the programs still need before this can be a public download:

1. The addresses and the package key in crates/swanomaly-miner/src/launch.rs are set; check that
   they answer (they are not all served today). Build with no SWANOMALY_TEST_* variable.
2. The definitive network folder: genesis.json, genesis.hash, the real-data files of that genesis,
   packages/ signed with the mainnet release key (engines for Linux and Windows, CPU and CUDA).
   Leave peers.txt without any line: a shipped package
   depends on no single machine. With none, the node asks the DNS seeds built into it (node-uk, node-us-east, node-us-central, node-japan .swanomaly.org, port 18600), which
   must accept connections. No TEST-NETWORK file in it.
3. The application identifier is org.swanomaly.miner (apps/desktop/src-tauri/tauri.conf.json). It names the settings folder:
   over an earlier test build the settings start again; the wallet stays in the Windows Credential Manager.
4. Check on a second, clean Windows PC (docs/runbooks/clean-machine-test.md).
5. Publish with the SHA-256 values. Optionally sign the .exe with a Windows code-signing
   certificate. The Tauri updater is off in this build on purpose.
