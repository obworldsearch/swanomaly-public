# Runs on a Windows machine: every engine library built by tools/build-engines-windows.sh and tools/build-cuda-engines-windows.sh against its golden vectors
# through the C ABI (swanomaly-miner self-test --engine --table --version --golden --device, ids read from the table manifests of this checkout).
# The AVX2 libraries are run only when this CPU has AVX2 (Windows reports it); the miner picks the same way at run time. A CUDA library (windows-x86_64-cuda.dll)
# runs on GPU 0 of this machine (device index 1) and refuses to start if the GPU does not reproduce the reference; the other libraries run on the CPU (device 0).
# Every line must end in 1000/1000 golden vectors: a library that exits 0 with any other count fails. With -Speed <seconds> the attempts per second of each
# library follow its check (the miner's own `benchmark`; run it on a quiet machine). With -CudaOnly only the CUDA libraries are run.
#
# <dir> holds <table>-v<n>\windows-x86_64*.dll next to swanomaly-miner.exe (the output of the two build scripts), or a staged tree
# (<stage>\tables\<table>-v<n>\engines\windows-x86_64*.dll, with -Miner <path to swanomaly-miner.exe>): that checks the very bytes that will be signed.
#
#   powershell -ExecutionPolicy Bypass -File tools\check-engines-windows.ps1 <dir with swanomaly-miner.exe and the table folders> [-CudaOnly] [-Speed 5] [-Miner <exe>]
param(
    [Parameter(Mandatory = $true)][string]$Dir,
    [switch]$CudaOnly,
    [int]$Speed = 0,
    [string]$Miner = ""
)
$ErrorActionPreference = "Continue"
$root = Split-Path -Parent $PSScriptRoot
if ($Miner -eq "") { $Miner = Join-Path $Dir "swanomaly-miner.exe" }
if (-not (Test-Path $Miner)) { Write-Host "FAIL: no miner at $Miner"; exit 1 }

# PF_AVX2_INSTRUCTIONS_AVAILABLE = 40, PF_AVX512F_INSTRUCTIONS_AVAILABLE = 41.
Add-Type -Namespace Swn -Name Cpu -MemberDefinition '[System.Runtime.InteropServices.DllImport("kernel32.dll")] public static extern bool IsProcessorFeaturePresent(uint f);'
$hasAvx2 = [Swn.Cpu]::IsProcessorFeaturePresent(40)
$hasAvx512 = [Swn.Cpu]::IsProcessorFeaturePresent(41)

$failed = 0
$run = 0
$skipped = 0
foreach ($lib in Get-ChildItem -Path $Dir -Recurse -Filter "windows-x86_64*.dll" | Sort-Object FullName) {
    $folder = $lib.Directory.Name                      # e.g. swx-04-v1 (a staged tree: tables\swx-04-v1\engines\<lib>)
    if ($folder -eq "engines") { $folder = $lib.Directory.Parent.Name }
    $device = 0
    if ($lib.Name -like "*-cuda.dll") { $device = 1 }
    elseif ($lib.Name -like "*-avx512.dll" -and -not $hasAvx512) { Write-Host "skip $folder\$($lib.Name): this CPU has no AVX-512"; $skipped++; continue }
    elseif ($lib.Name -like "*-avx2.dll" -and -not $hasAvx2) { Write-Host "skip $folder\$($lib.Name): this CPU has no AVX2"; $skipped++; continue }
    if ($CudaOnly -and $device -eq 0) { continue }
    $version = [int]($folder -replace '^.*-v', '')
    $code = $folder -replace '-v\d+$', ''
    $manifest = Join-Path $root "tables\$($code)\v$version\manifest.toml"
    $run++
    if (-not (Test-Path $manifest)) { $failed++; Write-Host "FAIL $folder\$($lib.Name): no table $code v$version in this checkout"; continue }
    $id = [int](((Select-String -Path $manifest -Pattern '^id\s*=\s*(\d+)' | Select-Object -First 1).Matches[0].Groups[1].Value))
    $out = & $Miner self-test --engine $lib.FullName --table $id --version $version --golden (Join-Path $root "tables\$code\v$version\golden\v$version.json") --device $device 2>&1 | ForEach-Object { "$_" } | Select-Object -Last 1
    if ($LASTEXITCODE -ne 0 -or "$out" -notlike "*1000/1000 golden vectors") { $failed++; Write-Host "FAIL $folder\$($lib.Name): $out"; continue }
    Write-Host "ok   $folder\$($lib.Name): $out"
    if ($Speed -gt 0) {
        & $Miner benchmark --table $id --version $version --seconds $Speed --engine $lib.FullName --device $device 2>&1 | ForEach-Object { "$_" } |
            Where-Object { $_ -like "*attempts/s*" } | ForEach-Object { Write-Host ("     speed: " + ($_ -replace '^table \d+ v\d+ \(.*\): ', '')) }
    }
}
if ($run -eq 0) { Write-Host "FAIL: no windows-x86_64*.dll to check under $Dir"; exit 1 }
if ($failed -ne 0) { Write-Host "$failed of $run engine libraries failed"; exit 1 }
Write-Host "all $run engine libraries pass ($skipped skipped)"
