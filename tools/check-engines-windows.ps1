# Runs on a Windows machine: every engine library built by tools/build-engines-windows.sh against its golden vectors
# through the C ABI (swanomaly-miner self-test --table --version, ids read from the table manifests of this checkout).
# The AVX2 libraries are run only when this CPU has AVX2; the miner picks the same way at run time.
#
#   powershell -ExecutionPolicy Bypass -File tools\check-engines-windows.ps1 <dir with swanomaly-miner.exe and the table folders>
param([Parameter(Mandatory = $true)][string]$Dir)
$ErrorActionPreference = "Continue"
$root = Split-Path -Parent $PSScriptRoot
$miner = Join-Path $Dir "swanomaly-miner.exe"
$failed = 0
$run = 0
foreach ($lib in Get-ChildItem -Path $Dir -Recurse -Filter "windows-x86_64*.dll") {
    $folder = $lib.Directory.Name                      # e.g. geo-08-v2
    $version = [int]($folder -replace '^.*-v', '')
    $code = $folder -replace '-v\d+$', ''
    $manifest = Join-Path $root "tables\$($code)\v$version\manifest.toml"
    $id = [int](((Select-String -Path $manifest -Pattern '^id\s*=\s*(\d+)' | Select-Object -First 1).Matches[0].Groups[1].Value))
    $out = & $miner self-test --engine $lib.FullName --table $id --version $version --golden (Join-Path $root "tables\$code\v$version\golden\v$version.json") 2>&1 | ForEach-Object { "$_" } | Select-Object -Last 1
    $run++
    if ($LASTEXITCODE -ne 0) { $failed++; Write-Host "FAIL $folder\$($lib.Name): $out" }
    else { Write-Host "ok   $folder\$($lib.Name): $out" }
}
if ($failed -ne 0) { Write-Host "$failed of $run engine libraries failed"; exit 1 }
Write-Host "all $run engine libraries pass"
