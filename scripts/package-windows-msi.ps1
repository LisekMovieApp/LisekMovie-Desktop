<#
.SYNOPSIS
  Builds dist/lisekmovie-<version>-windows-<arch>-setup.msi from the portable
  folder made by scripts/package-windows.ps1.

.DESCRIPTION
  Uses the WiX Toolset v5 .NET tool (`dotnet tool install --global wix --version 5.0.2`).
  The installer holds the same files as the portable zip, minus the portable
  marker, so an installed copy keeps its data in %APPDATA%.
#>
param(
    [ValidateSet('x86_64', 'aarch64')] [string]$MpvArch = 'x86_64'
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$version = ((Get-Content (Join-Path $root 'Cargo.toml')) -match '^version\s*=' | Select-Object -First 1).Split('"')[1]
$stage = Join-Path $root "dist/lisekmovie-$version-windows-$MpvArch-portable"
if (-not (Test-Path (Join-Path $stage 'lisekmovie.exe'))) { throw "missing portable folder $stage" }

# MSI versions are numeric: 0.1.0-rc1 -> 0.1.0.
$msiVersion = ($version -split '-')[0]
$wixArch = if ($MpvArch -eq 'aarch64') { 'arm64' } else { 'x64' }

# Windows wants an .ico for shortcuts: wrap the 192 px PNG (Vista+ PNG icons).
$png = [IO.File]::ReadAllBytes((Join-Path $root 'assets/icons/app/icon-192.png'))
$ico = Join-Path $root 'dist/lisekmovie.ico'
$ms = New-Object IO.MemoryStream
$w = New-Object IO.BinaryWriter($ms)
$w.Write([UInt16]0); $w.Write([UInt16]1); $w.Write([UInt16]1)
$w.Write([Byte]192); $w.Write([Byte]192); $w.Write([Byte]0); $w.Write([Byte]0)
$w.Write([UInt16]1); $w.Write([UInt16]32); $w.Write([UInt32]$png.Length); $w.Write([UInt32]22)
$w.Write($png); $w.Flush()
[IO.File]::WriteAllBytes($ico, $ms.ToArray())

$msi = Join-Path $root "dist/lisekmovie-$version-windows-$MpvArch-setup.msi"
wix build (Join-Path $root 'packaging/windows/lisekmovie.wxs') `
    -arch $wixArch `
    -d "Version=$msiVersion" -d "SourceDir=$stage" -d "IconFile=$ico" `
    -o $msi
if ($LASTEXITCODE -ne 0) { throw "wix build failed ($LASTEXITCODE)" }
$hash = (Get-FileHash -Algorithm SHA256 $msi).Hash.ToLowerInvariant()
Set-Content -Path "$msi.sha256" -Value "$hash  $(Split-Path -Leaf $msi)" -NoNewline
Write-Host "Packaged $msi ($hash)"
