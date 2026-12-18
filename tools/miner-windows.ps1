# Windows download of the command-line miner (ADR 0070): swanomaly-miner.exe and its quick-start
# guide in a zip. Needs, on the Windows machine: the Rust toolchain (rustup, MSVC target) and the
# Visual Studio Build Tools C++ workload. The C runtime is linked into the .exe, so a PC without the
# Visual C++ redistributable can run it. Nothing is signed or uploaded: sign the output with
# tools/release/publish.mjs.
#
#   powershell -ExecutionPolicy Bypass -File tools\miner-windows.ps1
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root
foreach ($tool in @("cargo", "rustc")) {
    if (-not (Get-Command $tool -ErrorAction SilentlyContinue)) { throw "$tool is not installed (see ADR 0070)" }
}
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $root "target" }
. (Join-Path $PSScriptRoot "windows\rustflags.ps1")
Set-DownloadRustFlags $root
cargo build --release --locked --target x86_64-pc-windows-msvc -p swanomaly-miner
if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }
$exe = Join-Path $target "x86_64-pc-windows-msvc\release\swanomaly-miner.exe"
Assert-NoProfilePath $exe
$reported = & $exe --version
if ($LASTEXITCODE -ne 0) { throw "swanomaly-miner.exe --version failed" }
$version = ($reported -split " ")[-1]
$name = "swanomaly-miner-$version-windows-x64"
$out = Join-Path $target "installers\$version"
$stage = Join-Path $out $name
if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
New-Item -ItemType Directory -Force $stage | Out-Null
Copy-Item $exe $stage
(Get-Content tools\windows\miner-README.txt -Raw).Replace("@VERSION@", $version) |
    Set-Content -NoNewline -Encoding ascii (Join-Path $stage "README.txt")
$zip = Join-Path $out "$name.zip"
Compress-Archive -Path $stage -DestinationPath $zip -Force
Remove-Item -Recurse -Force $stage
Get-FileHash $zip -Algorithm SHA256
