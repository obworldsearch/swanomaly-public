# Windows installer of the desktop app (ADR 0070): the NSIS per-user setup .exe from the Tauri
# bundler. Needs, on the Windows machine: the Rust toolchain (rustup, MSVC target), the Visual Studio
# Build Tools C++ workload, Node and pnpm. No code-signing certificate: SmartScreen warns on first
# launch, and the download page explains it. Sign the output with tools/release/publish.mjs.
#
#   powershell -ExecutionPolicy Bypass -File tools\desktop-installers.ps1
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root
foreach ($tool in @("cargo", "rustc", "node", "pnpm")) {
    if (-not (Get-Command $tool -ErrorAction SilentlyContinue)) { throw "$tool is not installed (see ADR 0070)" }
}
$version = (Get-Content apps\desktop\src-tauri\tauri.conf.json -Raw | ConvertFrom-Json).version
$out = Join-Path $root "target\installers\$version"
# A native tool that fails does not stop a PowerShell script: check each one, so an installer left by
# an earlier build is never taken for the new one.
function Assert-Done($step) { if ($LASTEXITCODE -ne 0) { throw "$step failed (exit code $LASTEXITCODE)" } }
. (Join-Path $PSScriptRoot "windows\rustflags.ps1")
Set-DownloadRustFlags $root
pnpm install --frozen-lockfile
Assert-Done "pnpm install"
pnpm --filter @swanomaly/design-tokens build
Assert-Done "design tokens build"
pnpm --filter @swanomaly/desktop build
Assert-Done "desktop interface build"
Push-Location apps\desktop
pnpm exec tauri build --bundles nsis --ci
Pop-Location
Assert-Done "tauri build"
Assert-NoProfilePath (Join-Path $root "target\release\swanomaly-desktop.exe")
New-Item -ItemType Directory -Force $out | Out-Null
Get-ChildItem -Recurse target\release\bundle\nsis -Filter *-setup.exe | Copy-Item -Destination $out
Get-ChildItem $out | ForEach-Object { Get-FileHash $_.FullName -Algorithm SHA256 }
