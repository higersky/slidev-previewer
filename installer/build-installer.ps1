# Builds the Slidev Packager Windows installer (Inno Setup).
#
# Usage:
#   pwsh installer/build-installer.ps1            # build Rust + installer
#   pwsh installer/build-installer.ps1 -SkipBuild # only re-run ISCC
#   pwsh installer/build-installer.ps1 -Version 0.2.0
#
# Requires: Rust toolchain and Node ^20.19 / >=22.12 with `npm install`
# already run in the repo root (both unless -SkipBuild), and Inno Setup
# 6.0.6+/7.x. The build script bundles the UI with Vite via npm.
# ISCC.exe is located via, in order: PATH, winget install location.
param(
    [switch]$SkipBuild,
    [string]$Version
)

$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot

# Read the workspace version from Cargo.toml when not explicitly given.
if (-not $Version) {
    $cargoToml = Get-Content (Join-Path $repo 'Cargo.toml') -Raw
    if ($cargoToml -notmatch '(?m)^version\s*=\s*"([^"]+)"') {
        throw 'Cannot read version from Cargo.toml'
    }
    $Version = $Matches[1]
}
Write-Host "Version: $Version"

if (-not $SkipBuild) {
    Write-Host 'Building Rust binaries (release)...'
    # The slidev-preview build script bundles the UI with Vite first, so
    # `npm install` must have been run (see the README).
    cargo build --release --manifest-path (Join-Path $repo 'Cargo.toml')
}

$exes = @(
    (Join-Path $repo 'target/release/slidev-preview.exe')
    (Join-Path $repo 'target/release/slidev-pack.exe')
)
foreach ($exe in $exes) {
    if (-not (Test-Path $exe)) {
        throw "Missing $exe - run without -SkipBuild first."
    }
}

$iscc = Get-Command 'ISCC.exe' -ErrorAction SilentlyContinue
if (-not $iscc) {
    $candidates = @(
        (Join-Path $env:ProgramFiles 'Inno Setup 7\ISCC.exe')
        (Join-Path ${env:ProgramFiles(x86)} 'Inno Setup 7\ISCC.exe')
        (Join-Path $env:ProgramFiles 'Inno Setup 6\ISCC.exe')
        (Join-Path ${env:ProgramFiles(x86)} 'Inno Setup 6\ISCC.exe')
        (Join-Path $env:LOCALAPPDATA 'Programs\Inno Setup 7\ISCC.exe')
        (Join-Path $env:LOCALAPPDATA 'Programs\Inno Setup 6\ISCC.exe')
    )
    $iscc = $candidates | Where-Object { Test-Path $_ } | Select-Object -First 1
}
if (-not $iscc) {
    throw 'ISCC.exe not found. Install Inno Setup: winget install --id JRSoftware.InnoSetup.7 -e -s winget'
}
$isccPath = if ($iscc -is [string]) { $iscc } else { $iscc.Source }
Write-Host "Inno Setup compiler: $isccPath"

& $isccPath (Join-Path $repo 'installer/slidev-preview.iss') "/DMyAppVersion=$Version"
if ($LASTEXITCODE -ne 0) {
    throw "ISCC failed with exit code $LASTEXITCODE"
}

$out = Join-Path $repo "target/installer/slidev-packager-$Version-x64-setup.exe"
Write-Host "Installer written to $out"
