# Builds Media Renamer for Windows and its installer, for the version in Cargo.toml:
#   dist\MediaRenamer2.exe        the program on its own
#   dist\MediaRenamer2-Setup.exe  the installer
# Needs Rust and Inno Setup 6.7 or newer (https://jrsoftware.org/isdl.php).
# Run from anywhere:  powershell -ExecutionPolicy Bypass -File installer\build-setup.ps1 [-Test]
param([switch]$Test)   # -Test: a "Media Renamer TEST" setup with its own ID, for trying the installer
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot

$version = (Select-String -Path "$root\Cargo.toml" -Pattern '^version = "(.+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
if (-not $version) { throw 'No version in Cargo.toml' }

$iscc = @(
    "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe",
    "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe",
    "$env:ProgramFiles\Inno Setup 6\ISCC.exe"
) | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $iscc) { $iscc = (Get-Command ISCC.exe -ErrorAction SilentlyContinue).Source }
if (-not $iscc) { throw 'Inno Setup 6 (ISCC.exe) not found. Install it from https://jrsoftware.org/isdl.php' }

Push-Location $root
try {
    Write-Host "Building Media Renamer $version"
    cargo build --release --locked
    if ($LASTEXITCODE -ne 0) { throw 'cargo build failed' }
    New-Item -ItemType Directory -Force "$root\dist" | Out-Null
    Copy-Item "$root\target\release\MediaRenamer2.exe" "$root\dist\MediaRenamer2.exe" -Force

    $defs = @("/DAppVersion=$version")
    if ($Test) { $defs += '/DTestBuild' }
    & $iscc /Q @defs "$root\installer\MediaRenamer2.iss"
    if ($LASTEXITCODE -ne 0) { throw 'Inno Setup failed' }
    Get-ChildItem "$root\dist\MediaRenamer2*.exe" | Format-Table Name, Length, LastWriteTime
} finally {
    Pop-Location
}
