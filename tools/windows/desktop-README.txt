Swanomaly Miner desktop app @VERSION@ - Windows 64-bit installer
================================================================

File: swanomaly-desktop-@VERSION@-setup.exe

PART A - FOR PEOPLE WHO DOWNLOAD THE APP
----------------------------------------

What it is
  The Swanomaly Miner desktop app: a window and a tray icon to create or restore a wallet, mine
  and see your balance. It joins the public testnet out of the box. Testnet coins are not money.
  Your wallet keys stay on your computer, sealed with your password.

What you need
  Windows 10 or 11, 64-bit, an internet connection. The app uses Microsoft Edge WebView2, which
  is part of Windows 11 and of current Windows 10. If your PC does not have it, the installer
  downloads Microsoft's small WebView2 setup from Microsoft the first time it is needed.

Install
  1. Compare the file with the SHA-256 published next to the download (PowerShell):
         Get-FileHash .\swanomaly-desktop-@VERSION@-setup.exe -Algorithm SHA256
  2. Double-click the file. It installs for your Windows account only, in
     %LOCALAPPDATA%\Swanomaly Miner. It does not ask for administrator rights.
  3. Start "Swanomaly Miner" from the Start menu. Silent install, for a script:
         .\swanomaly-desktop-@VERSION@-setup.exe /S
     Uninstall: Settings > Apps > Swanomaly Miner, or run uninstall.exe in the install folder.

This build is not signed with a Windows code-signing certificate
  Windows may stop an unsigned program. SmartScreen shows "Windows protected your PC": use "More
  info", then "Run anyway", once you have checked the SHA-256. Windows 11 "Smart App Control",
  when it is on, is stricter: it can block the installer and offers no way to allow only this one
  (it can be turned off only for good, and we do not ask you to). The blocked file can still be
  used on a PC where Smart App Control is off. A signed build is planned.

First launch
  The app opens on a welcome screen: "Create a wallet" (write the 24 words on paper, they are the
  only way back), "Import a recovery phrase", or "Payout address only" (mine for an address you
  already have, with no wallet on this PC), then press Start mining. The first time a table is drawn, the app
  downloads that table's signed engine package, checks its signature and the hash recorded on the
  chain, and only then runs it. Nothing unsigned is ever run. Packages are cached under
  %LOCALAPPDATA%, so each one downloads once.
  The app has no automatic update in this build: new versions come from the download page.

PART B - FOR THE FOUNDER: WHAT IS LEFT TO DO BEFORE PUBLISHING (not for download)
---------------------------------------------------------------------------------

The installer contains no engine. On a first run the app mines the public testnet only if the
signed engine packages exist at the package address built into the app. Nothing below has been
done by the build, and no key was used.

1. Build the engine libraries for Windows (every launch table, portable and AVX2), in the image
   swanomaly-dev-win:2:
       SWANOMALY_DEV_IMAGE=swanomaly-dev-win:2 tools/dev.sh tools/build-engines-windows.sh /work/.cargo-target/winpkg
   Check them on a Windows machine first: tools\check-engines-windows.ps1 (golden vectors).
2. For each table, build one package that carries both Windows libraries (layout B.8) and the
   Linux ones, and SIGN IT WITH THE RELEASE KEY (the founder's key, kept off this machine):
       swanomaly-pkg build --manifest <table>/manifest.public.toml \
           --engine linux-x86_64.so=<...> \
           --engine windows-x86_64.dll=<...>/windows-x86_64.dll \
           --engine windows-x86_64-avx2.dll=<...>/windows-x86_64-avx2.dll \
           --release-secret <release secret key file> --out <table>.aurpkg
   Never use --devnet for a published package: that key is public.
3. The public key of that release key must be the one written in the app and in the miner
   README: TESTNET_RELEASE_KEY in crates/desktop-core/src/lib.rs. If the key differs, change the
   constant and rebuild: the app refuses every package that another key signed.
4. Record each package hash in the network's table registry (genesis / on-chain registry), then
   upload each package under the name <package_hash>.aurpkg to the package address in the app,
   TESTNET_PACKAGES in crates/desktop-core/src/lib.rs (https://swanomaly.org/packages at the time
   of writing). The node address (TESTNET_NODE) and the API address (TESTNET_API) must answer
   on https with a certificate that Windows trusts.
5. Check on a clean Windows PC: install, create a wallet, press Start mining, see "Mining" and a
   hash rate, and the package files appear in the packages cache.
6. Publish the setup .exe, the miner .zip and their SHA-256 values on the download page.
   Optionally sign the .exe with a Windows code-signing certificate (removes the SmartScreen
   warning over time; an EV certificate removes it at once). The Tauri updater is off in this
   build on purpose (its TLS root list license is not cleared yet).
Also still to decide: the application identifier in apps/desktop/src-tauri/tauri.conf.json is
still the placeholder "example.swanomaly.miner" (it names the app-data folder: changing it later
moves where the wallet record and settings live, so settle it before the first release).
