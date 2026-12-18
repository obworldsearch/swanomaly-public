# Rust flags of every Windows download, dot-sourced by tools\miner-windows.ps1 and
# tools\desktop-installers.ps1.
#
# - crt-static: the C runtime is linked in, so a PC without the Visual C++ redistributable can run it.
# - remap-path-prefix and PDBALTPATH: Rust writes source paths into the program (panic and log
#   locations) and the linker writes the path of the .pdb. Without these the download carries the
#   builder's Windows user name and folders.
#
# CARGO_ENCODED_RUSTFLAGS (0x1F-separated) because the paths may contain spaces. For the same path
# the last remap wins, so the general prefix comes first.
function Set-DownloadRustFlags($root) {
    $cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE ".cargo" }
    $rustupHome = if ($env:RUSTUP_HOME) { $env:RUSTUP_HOME } else { Join-Path $env:USERPROFILE ".rustup" }
    $flags = @(
        "-Ctarget-feature=+crt-static",
        "--remap-path-prefix=$($env:USERPROFILE)=home",
        "--remap-path-prefix=$cargoHome=cargo",
        "--remap-path-prefix=$rustupHome=rustup",
        "--remap-path-prefix=$root=swanomaly",
        "-Clink-arg=/PDBALTPATH:%_PDB%"
    )
    $env:CARGO_ENCODED_RUSTFLAGS = $flags -join [string][char]0x1F
}

# Fails when a built program still contains the builder's profile folder.
function Assert-NoProfilePath($file) {
    $text = [Text.Encoding]::GetEncoding(28591).GetString([IO.File]::ReadAllBytes($file))
    foreach ($path in @($env:USERPROFILE, $env:USERPROFILE.Replace("\", "/"))) {
        if ($text.IndexOf($path, [StringComparison]::OrdinalIgnoreCase) -ge 0) {
            throw "$file contains the builder's profile folder: do not distribute it"
        }
    }
}
