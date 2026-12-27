# PyTorch for the neural experiments (not needed by the hub, the miner or any node). Downloads about 2.2 GB, installs about 5 GB.
#
#   powershell -ExecutionPolicy Bypass -File install-torch.ps1 -Folder <new folder on C:> [-JetReader]
#
# An environment of its own (venv without the system packages, pip's own settings ignored). Every package is named here with its
# version and the SHA-256 of its file; pip installs exactly these (--require-hashes --no-deps), then `pip check` and a comparison of
# the installed list must pass: nothing else can come in. Official indexes only; no download cache is kept. Refuses to start if it
# could leave less than 40 GB free. -JetReader adds hdf5plugin, which reads the Blosc-compressed CERN jet files.
# Versions and digests read on the indexes on 2026-12-25. Written for Windows, Python 3.12 to 3.14.
param([Parameter(Mandatory = $true)][string]$Folder, [switch]$JetReader)
$ErrorActionPreference = 'Stop'

function Get-FreeGB { [math]::Round((Get-PSDrive C).Free / 1e9, 1) }
function Assert-Done([string]$what) { if ($LASTEXITCODE) { throw "$what failed" } }

$before = Get-FreeGB
if ($before -lt 48) { throw "only $before GB free: 48 are needed (7 at the peak, 40 to keep, 1 of margin)" }
if (Test-Path $Folder) { throw "$Folder exists: give a new folder" }
python -c "import sys; sys.exit(not (3, 12) <= sys.version_info[:2] <= (3, 14))"
Assert-Done 'Python 3.12 to 3.14 check'
python -m venv $Folder
Assert-Done 'venv'
$python = Join-Path $Folder 'Scripts\python.exe'

# PyTorch (BSD-3-Clause), from the PyTorch index
$torch = @'
torch==2.14.1+cu130 \
    --hash=sha256:0a09031e93632d14ef49553acd6211ece3ae9cdc0969a369b8c24e3cc4d15be9 \
    --hash=sha256:f064c797bb497daf2b2b5e32b6d794abef087e3f24e758e6c6f8010bd2698319 \
    --hash=sha256:e25757e423be3c107a36d7495fa5aeb021b9ab506457cd7c7e068505f0283ae0
'@
# everything else, from PyPI: what PyTorch declares on Windows, then h5py and numpy
$others = @'
numpy==2.5.5 \
    --hash=sha256:919eb420662b0b4ba34889df503f3d5329775b0c1d5f7e5f5af4fba8315b1e30 \
    --hash=sha256:e0608d1585557b68dcb6a70a41654f7536567960afad79d91752d2863b242b68 \
    --hash=sha256:20145b11776d2f7570cd61351b156a51d3a341822282095baa819d87272bc710
h5py==3.16.0 \
    --hash=sha256:96b422019a1c8975c2d5dadcf61d4ba6f01c31f92bbde6e4649607885fe502d6 \
    --hash=sha256:18f2bbcd545e6991412253b98727374c356d67caa920e68dc79eab36bf5fedad \
    --hash=sha256:fa48993a0b799737ba7fd21e2350fa0a60701e58180fae9f2de834bc39a147ab
filelock==4.7.0 --hash=sha256:4683ff145006a0a568ae9ebcacedab5b7c36974ff1852beb8d24eb543b68769b
typing-extensions==4.16.0 --hash=sha256:481caa481374e813c1b176ada14e97f1f67a4539ce9cfeb3f350d78d6370c2e8
setuptools==84.2.1 --hash=sha256:ca140b45d5325a9478f880e351484f62fef15f336462e449ca0c03c873d589c2
sympy==1.14.0 --hash=sha256:e091cc3e99d2141a0ba2847328f5479b05d94a6635cb96148ccb3f34671bd8f5
mpmath==1.3.0 --hash=sha256:a0b2b9fe80bbcd81a6647ff13108738cfb482d481d826cc0e02f5b35e5c88d2c
networkx==3.7 --hash=sha256:e3fd2c13a7814cee3746340d8d7f8598a67f16a58bf47fb7f8793fab6efca1b0
jinja2==3.1.6 --hash=sha256:85ece4451f492d0c13c5dd7c13a64681a86afae63a5f347908daf103ce6d2f67
markupsafe==3.0.4 \
    --hash=sha256:11935df9bf455ed0c04eb87bcd720f02b1fe5e02128a9430f23aed6f93336fc7 \
    --hash=sha256:1f1f9477e174582b0a1b583d60b66e1f2cf5d3fe12cee985e4aedf44766600e5 \
    --hash=sha256:c1bc67752d5f21013cfe430df4062441714eab79f65a6a05e01505957e9c35fe
fsspec==2026.9.0 --hash=sha256:8dd6e646e99ea382bd85f97a45e6b526a442d79423a7dc673f1e2756d05fcb5f
'@
if ($JetReader) {  # hdf5plugin 7.1.0 (MIT; the compression filters it bundles carry their own free licences). Needs h5py only.
    $others += "`nhdf5plugin==7.1.0 --hash=sha256:fb4555696340a0dceb16f48ae5b65479f6a92ca90190ffeafc41905f17f5e325"
}
Set-Content -Encoding ascii -Path (Join-Path $Folder 'requirements-torch.txt') -Value $torch
Set-Content -Encoding ascii -Path (Join-Path $Folder 'requirements-pypi.txt') -Value $others

$common = @('-m', 'pip', '--isolated', 'install', '--no-cache-dir', '--only-binary=:all:', '--require-hashes', '--no-deps')
& $python @common --index-url https://pypi.org/simple --report (Join-Path $Folder 'report-pypi.json') -r (Join-Path $Folder 'requirements-pypi.txt')
Assert-Done 'the packages from PyPI'
& $python @common --index-url https://download.pytorch.org/whl/cu130 --report (Join-Path $Folder 'report-torch.json') -r (Join-Path $Folder 'requirements-torch.txt')
Assert-Done 'torch'

& $python -m pip --isolated check
Assert-Done 'the dependency check (a package needs something that is not listed here)'
$listed = [regex]::Matches("$torch`n$others", '(?m)^([A-Za-z0-9_.-]+)==') | ForEach-Object { $_.Groups[1].Value.ToLower() }
$installed = (& $python -m pip --isolated list --format=json | ConvertFrom-Json) | ForEach-Object { $_.name.ToLower().Replace('_', '-') }
$extra = $installed | Where-Object { $_ -ne 'pip' -and $listed -notcontains $_ }
if ($extra) { throw "installed but not listed: $($extra -join ', ')" }
& $python -m pip --isolated freeze | Tee-Object -FilePath (Join-Path $Folder 'installed.txt')

& $python -I -c "import torch, numpy, h5py; print('torch', torch.__version__, 'cuda', torch.cuda.is_available(), 'h5py', h5py.__version__)"
Assert-Done 'the import check'
if ($JetReader) {
    & $python -I -c "import h5py, hdf5plugin, sys; print('hdf5plugin', hdf5plugin.version, 'blosc', h5py.h5z.filter_avail(32001)); sys.exit(not h5py.h5z.filter_avail(32001))"
    Assert-Done 'the Blosc filter check'
}
"free: $before GB before, $(Get-FreeGB) GB after"
